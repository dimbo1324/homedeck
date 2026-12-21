use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::testkit::{context, output};

#[tokio::test]
async fn export_posts_to_the_route_and_prints_the_three_counts() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/export/markdown"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "written": 3, "unchanged": 5, "failed": 1 })),
        )
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::run(&context).await.expect("ok");
    assert!(
        output(&context).contains("3 notes written, 5 unchanged, 1 failed"),
        "{}",
        output(&context)
    );
}
