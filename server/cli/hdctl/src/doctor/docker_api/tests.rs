use std::path::PathBuf;

use pretty_assertions::assert_eq;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{Endpoint, RawResponse, exchange, parse_response};
use crate::layout::Vars;

fn vars(pairs: &[(&str, &str)]) -> Vars {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

#[test]
fn a_plain_answer_is_cut_at_its_content_length() {
    let raw =
        b"HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}trailing";
    assert_eq!(
        parse_response(raw),
        Ok(RawResponse {
            status: 200,
            body: b"{}".to_vec()
        })
    );
}

#[test]
fn an_answer_without_a_length_is_read_to_the_end() {
    let raw = b"HTTP/1.0 200 OK\r\n\r\n[1,2]";
    assert_eq!(parse_response(raw).expect("ok").body, b"[1,2]");
}

#[test]
fn a_chunked_answer_is_put_together() {
    let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n[1,2\r\n3;ext=1\r\n,3]\r\n0\r\n\r\n";
    assert_eq!(parse_response(raw).expect("ok").body, b"[1,2,3]");
}

#[test]
fn a_status_other_than_200_is_read() {
    let raw = b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n";
    assert_eq!(parse_response(raw).expect("ok").status, 403);
}

#[test]
fn a_broken_answer_is_an_error_not_a_panic() {
    for raw in [
        &b""[..],
        b"HTTP/1.0 200 OK\r\n",
        b"nonsense\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n10\r\nshort",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
    ] {
        assert!(parse_response(raw).is_err(), "{raw:?}");
    }
}

#[test]
fn the_endpoint_follows_docker_host_on_the_host_and_the_proxy_in_a_container() {
    assert_eq!(
        Endpoint::resolve(&vars(&[("DOCKER_HOST", "tcp://10.0.0.5:2375/")]), false),
        Some(Endpoint::Http("http://10.0.0.5:2375".to_string()))
    );
    assert_eq!(
        Endpoint::resolve(
            &vars(&[("DOCKER_HOST", "unix:///run/user/1000/docker.sock")]),
            false
        ),
        Some(Endpoint::Unix(PathBuf::from("/run/user/1000/docker.sock")))
    );
    assert_eq!(
        Endpoint::resolve(
            &vars(&[("DOCKER_HOST", "npipe:////./pipe/docker_engine")]),
            false
        ),
        Some(Endpoint::Pipe(r"\\.\pipe\docker_engine".to_string()))
    );
    assert_eq!(
        Endpoint::resolve(&vars(&[("DOCKER_HOST", "ssh://nobody")]), false),
        None
    );
    assert!(Endpoint::resolve(&vars(&[]), false).is_some());
    assert_eq!(
        Endpoint::resolve(
            &vars(&[("DOCKER_PROXY_URL", "http://docker-proxy:2375/")]),
            true
        ),
        Some(Endpoint::Http("http://docker-proxy:2375".to_string()))
    );
    assert_eq!(
        Endpoint::resolve(&vars(&[("DOCKER_HOST", "tcp://x:1")]), true),
        None,
        "a container never reaches the host's own socket"
    );
}

#[tokio::test]
async fn a_request_over_a_byte_stream_sends_http_one_zero_and_reads_the_answer() {
    let (client, mut server) = tokio::io::duplex(4096);
    let serving = tokio::spawn(async move {
        let mut seen = Vec::new();
        let mut buffer = [0_u8; 512];
        while !seen.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = server.read(&mut buffer).await.expect("a read");
            seen.extend_from_slice(&buffer[..read]);
        }
        server
            .write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 18\r\n\r\n{\"Version\":\"27.3\"}")
            .await
            .expect("a write");
        server.shutdown().await.expect("a shutdown");
        String::from_utf8(seen).expect("text")
    });
    let response = exchange(client, "/version").await.expect("an answer");
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"{\"Version\":\"27.3\"}");
    let request = serving.await.expect("the server task");
    assert!(
        request.starts_with("GET /version HTTP/1.0\r\n"),
        "{request}"
    );
    assert!(request.contains("Connection: close"), "{request}");
}

#[tokio::test]
async fn http_endpoints_return_json_and_name_a_refusal() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Version": "27.3.1" })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/containers/json"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;
    let endpoint = Endpoint::Http(server.uri());
    assert_eq!(
        endpoint.get_json("/version").await.expect("json")["Version"],
        "27.3.1"
    );
    assert_eq!(
        endpoint
            .get_json("/containers/json?all=true")
            .await
            .expect_err("refused"),
        "Docker answered HTTP 403"
    );
}

#[tokio::test]
async fn a_dead_http_endpoint_is_an_error_that_names_no_address() {
    let error = Endpoint::Http("http://127.0.0.1:1".to_string())
        .get_json("/version")
        .await
        .expect_err("refused");
    assert_eq!(error, "cannot connect to Docker over HTTP");
}

#[cfg(unix)]
#[tokio::test]
async fn a_missing_socket_is_an_error() {
    let error = Endpoint::Unix(PathBuf::from("/definitely/not/docker.sock"))
        .get_json("/version")
        .await
        .expect_err("missing");
    assert!(
        error.starts_with("cannot open /definitely/not/docker.sock"),
        "{error}"
    );
}
