use proptest::prelude::*;

use super::*;

fn frame(stream: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![stream, 0, 0, 0];
    out.extend_from_slice(&u32::try_from(payload.len()).expect("small").to_be_bytes());
    out.extend_from_slice(payload);
    out
}

fn split_all(chunks: &[&[u8]]) -> Vec<Vec<u8>> {
    let mut splitter = LineSplitter::default();
    let mut lines = Vec::new();
    for chunk in chunks {
        splitter.feed(chunk, &mut lines);
    }
    splitter.finish(&mut lines);
    lines
}

fn texts(lines: &[Vec<u8>]) -> Vec<String> {
    lines
        .iter()
        .map(|line| String::from_utf8_lossy(line).into_owned())
        .collect()
}

#[test]
fn framed_output_becomes_its_lines_from_both_streams() {
    let mut stream = frame(1, b"first\n");
    stream.extend(frame(2, b"second\nthird\n"));
    assert_eq!(texts(&split_all(&[&stream])), ["first", "second", "third"]);
}

#[test]
fn a_terminal_container_sends_plain_text() {
    assert_eq!(
        texts(&split_all(&[
            b"2026-12-21T00:00:00Z one\r\n2026-12-21T00:00:01Z two\n"
        ])),
        ["2026-12-21T00:00:00Z one", "2026-12-21T00:00:01Z two"]
    );
}

#[test]
fn a_last_line_without_a_newline_is_still_a_line() {
    assert_eq!(texts(&split_all(&[&frame(1, b"a\nb")])), ["a", "b"]);
    assert_eq!(texts(&split_all(&[b"short"])), ["short"]);
}

#[test]
fn a_line_split_across_two_frames_is_joined() {
    let mut stream = frame(1, b"par");
    stream.extend(frame(1, b"tial\nnext\n"));
    assert_eq!(texts(&split_all(&[&stream])), ["partial", "next"]);
}

#[test]
fn empty_input_has_no_lines() {
    assert!(split_all(&[]).is_empty());
    assert!(split_all(&[b""]).is_empty());
}

proptest! {
    #[test]
    fn the_lines_do_not_depend_on_how_the_stream_arrives(
        payloads in proptest::collection::vec("[a-z0-9 ]{0,12}\n?", 1..8),
        cuts in proptest::collection::vec(1usize..40, 1..10),
    ) {
        let mut stream = Vec::new();
        for (index, payload) in payloads.iter().enumerate() {
            stream.extend(frame(1 + u8::try_from(index % 2).expect("tiny"), payload.as_bytes()));
        }
        let whole = split_all(&[&stream]);
        let mut pieces: Vec<&[u8]> = Vec::new();
        let mut rest: &[u8] = &stream;
        for cut in cuts.iter().cycle() {
            if rest.is_empty() {
                break;
            }
            let (head, tail) = rest.split_at((*cut).min(rest.len()));
            pieces.push(head);
            rest = tail;
        }
        prop_assert_eq!(split_all(&pieces), whole);
    }
}

#[test]
fn docker_puts_its_instant_in_front_of_each_line() {
    let (at, text) = split_timestamp(b"2026-12-21T03:04:05.123456789Z {\"a\":1}").expect("split");
    assert_eq!(at.to_string(), "2026-12-21T03:04:05.123456789Z");
    assert_eq!(text, b"{\"a\":1}");
    assert!(split_timestamp(b"no timestamp here").is_none());
    assert!(split_timestamp(b"nospace").is_none());
    assert!(split_timestamp(b"").is_none());
}

#[test]
fn a_json_object_line_is_kept_byte_for_byte() {
    let at: Timestamp = "2026-12-21T03:04:05Z".parse().expect("an instant");
    let line = br#"{"ts":"2026-12-21T03:04:05.1Z","level":"info","msg":"finished"}"#;
    let mut expected = line.to_vec();
    expected.push(b'\n');
    assert_eq!(record(at, line), expected);
}

#[test]
fn any_other_line_is_wrapped_so_the_file_stays_json_lines() {
    let at: Timestamp = "2026-12-21T03:04:05Z".parse().expect("an instant");
    for text in [
        &b"LOG:  database system is ready"[..],
        b"{not json",
        b"[1,2]",
        b"",
        b"\xff\xfe bytes",
    ] {
        let out = record(at, text);
        assert_eq!(out.last(), Some(&b'\n'));
        assert_eq!(out.iter().filter(|byte| **byte == b'\n').count(), 1);
        let value: serde_json::Value = serde_json::from_slice(&out[..out.len() - 1]).expect("json");
        assert_eq!(value["ts"], "2026-12-21T03:04:05Z");
        assert!(value["raw"].is_string());
    }
    let out = record(at, b"two words");
    assert_eq!(
        &out[..],
        b"{\"raw\":\"two words\",\"ts\":\"2026-12-21T03:04:05Z\"}\n".as_slice()
    );
}

#[test]
fn a_range_names_its_two_ends_without_characters_a_filesystem_dislikes() {
    let from: Timestamp = "2026-12-21T03:04:05Z".parse().expect("an instant");
    let to: Timestamp = "2026-12-21T04:00:00Z".parse().expect("an instant");
    let name = range_name(from, to);
    assert_eq!(name, "2026-12-21T03-04-05Z_2026-12-21T04-00-00Z");
    assert!(!name.contains(':'));
}
