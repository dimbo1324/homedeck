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
