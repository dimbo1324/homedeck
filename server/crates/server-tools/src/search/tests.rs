use pretty_assertions::assert_eq;

use super::*;

fn row(text: Option<&str>, aux: Option<&str>) -> MessageRow {
    MessageRow {
        chat_id: 1,
        msg_id: 1,
        date: server_db::to_db("2026-12-20T10:00:00Z".parse().unwrap()),
        text: text.map(str::to_string),
        aux_text: aux.map(str::to_string),
        sender_id: None,
        reply_to: None,
        urls: None,
        forwarded: false,
        deleted_at: None,
        edit_date: None,
        title: None,
        username: None,
        media_type: None,
    }
}

fn fused(msg_id: i64, date: &str) -> Fused {
    Fused {
        key: fuse::MsgKey { chat_id: 1, msg_id },
        date: date.parse().unwrap(),
        score: 1.0 / msg_id as f64,
    }
}

#[test]
fn sorts_are_parsed_and_unknown_ones_refused() {
    assert_eq!(Sort::parse(None).unwrap(), Sort::Relevance);
    assert_eq!(Sort::parse(Some("")).unwrap(), Sort::Relevance);
    assert_eq!(Sort::parse(Some(" Newest ")).unwrap(), Sort::Newest);
    assert_eq!(Sort::parse(Some("oldest")).unwrap(), Sort::Oldest);
    assert!(Sort::parse(Some("random")).is_err());
}

#[test]
fn a_text_query_can_be_reordered_by_date_but_a_dateless_one_keeps_its_order() {
    let input = || {
        vec![
            fused(1, "2026-12-01T00:00:00Z"),
            fused(2, "2026-12-03T00:00:00Z"),
            fused(3, "2026-12-02T00:00:00Z"),
        ]
    };
    let ids = |list: Vec<Fused>| list.iter().map(|f| f.key.msg_id).collect::<Vec<_>>();
    assert_eq!(ids(resort(input(), true, Sort::Newest)), [2, 3, 1]);
    assert_eq!(ids(resort(input(), true, Sort::Oldest)), [1, 3, 2]);
    assert_eq!(ids(resort(input(), true, Sort::Relevance)), [1, 2, 3]);
    assert_eq!(ids(resort(input(), false, Sort::Newest)), [1, 2, 3]);
}

#[test]
fn the_snippet_comes_from_the_attachment_text_when_only_it_matches() {
    let needles = vec!["comprobante".to_string()];
    let message = row(Some("mirá esto"), Some("comprobante de pago del alquiler"));
    assert_eq!(
        pick_body(&message, &needles),
        "comprobante de pago del alquiler"
    );
    let both = row(Some("el comprobante está acá"), Some("comprobante de pago"));
    assert_eq!(pick_body(&both, &needles), "el comprobante está acá");
}

#[test]
fn a_message_without_text_uses_its_attachment_text_and_no_needles_use_the_text() {
    assert_eq!(pick_body(&row(None, Some("transcript")), &[]), "transcript");
    assert_eq!(
        pick_body(&row(Some("   "), Some("transcript")), &["x".to_string()]),
        "transcript"
    );
    assert_eq!(pick_body(&row(Some("text"), Some("aux")), &[]), "text");
}

mod logging {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    use serde_json::Value;
    use server_common::logging::{JsonLayer, Sink, note};
    use server_common::process;
    use tracing_subscriber::EnvFilter;
    use tracing_subscriber::layer::SubscriberExt;

    use crate::error::{Result, ToolError};
    use crate::observed::observed;

    #[derive(Default)]
    struct Buffer(Mutex<Vec<u8>>);

    impl Sink for Buffer {
        fn line(&self, line: &[u8]) {
            self.0.lock().unwrap().extend_from_slice(line);
        }
    }

    const QUERY: &str = "ипотека Марии Гонзалес";

    fn capture(filter: &str, result: Result<()>) -> (Vec<Value>, String) {
        let buffer = Arc::new(Buffer::default());
        let layer = JsonLayer::new("agent", buffer.clone(), Arc::new(AtomicBool::new(false)));
        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new(filter))
            .with(layer);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        tracing::subscriber::with_default(subscriber, || {
            let _ = runtime.block_on(observed(process!(debug, "search.hybrid"), async {
                let _query = QUERY;
                note("cached", false);
                note("keyword", 40);
                note("trigram", 12);
                note("vector", 0);
                note("degraded", true);
                note("hits", 8);
                result
            }));
        });
        let raw = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
        let lines = raw
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        (lines, raw)
    }

    #[test]
    fn a_search_is_a_debug_line_with_row_counts_and_never_the_query() {
        let (lines, raw) = capture("debug", Ok(()));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["process"], "search.hybrid");
        assert_eq!(lines[0]["level"], "debug");
        assert_eq!(lines[0]["keyword"], 40);
        assert_eq!(lines[0]["trigram"], 12);
        assert_eq!(lines[0]["degraded"], true);
        assert_eq!(lines[0]["hits"], 8);
        assert!(!raw.contains("ипотека"));
        let (quiet, _) = capture("info", Ok(()));
        assert!(quiet.is_empty());
    }

    #[test]
    fn a_failed_search_says_its_code_and_not_the_query() {
        let (lines, raw) = capture("debug", Err(ToolError::invalid(QUERY)));
        assert_eq!(lines[0]["outcome"], "failed");
        assert_eq!(lines[0]["error"], "bad_request");
        assert!(!raw.contains("ипотека"));
    }
}
