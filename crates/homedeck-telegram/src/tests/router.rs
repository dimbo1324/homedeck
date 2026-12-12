use std::rc::Rc;

use homedeck_chats::layout::unrouted_deletes_path;

use super::fakes::*;
use crate::gateway::ChatEvent;
use crate::registry::Registry;
use crate::router::{Router, UNROUTED_KEEP_BYTES, UNROUTED_MAX_BYTES, cap_jsonl};

fn router(
    h: &Harness,
) -> (
    Router<ScriptedGateway>,
    Rc<crate::worker::ChatWorker<ScriptedGateway>>,
) {
    let worker = h.worker(CHAT, "Alpha");
    let registry = Rc::new(Registry::default());
    registry.add(Rc::clone(&worker));
    let router = Router::new(
        registry,
        h.dir.path().to_path_buf(),
        h.clock.clone(),
        h.env.io,
        h.env.notifier.clone(),
    );
    (router, worker)
}

#[test]
fn events_of_chats_outside_the_library_are_dropped() {
    run(async {
        let h = harness(|_, _| {});
        let (router, worker) = router(&h);
        let stranger = -1_005_555_555_555;
        router
            .handle(ChatEvent::New(message(stranger, 1, t0(), "elsewhere")))
            .await;
        router
            .handle(ChatEvent::Edited(message(stranger, 1, t0(), "elsewhere")))
            .await;
        router
            .handle(ChatEvent::Deleted {
                chat_id: Some(stranger),
                msg_ids: vec![1],
            })
            .await;
        assert_eq!(worker.pending_events(), 0);
        router
            .handle(ChatEvent::New(message(CHAT, 1, t0(), "ours")))
            .await;
        assert_eq!(worker.pending_events(), 1);
    });
}

#[test]
fn a_delete_without_chat_id_goes_to_the_unrouted_file() {
    run(async {
        let h = harness(|_, _| {});
        let (router, worker) = router(&h);
        router
            .handle(ChatEvent::Deleted {
                chat_id: None,
                msg_ids: vec![3, 4],
            })
            .await;
        assert_eq!(worker.pending_events(), 0, "it belongs to no worker");
        let text = std::fs::read_to_string(unrouted_deletes_path(h.dir.path())).expect("the file");
        assert_eq!(
            text,
            format!(
                "{{\"v\":1,\"kind\":\"delete\",\"chat_id\":null,\"msg_ids\":[3,4],\"detected_by\":\"event\",\"fetched_at\":\"{}\"}}\n",
                homedeck_chats::UtcSeconds(now0()).format_z()
            )
        );
    });
}

#[test]
fn the_unrouted_file_is_capped_at_two_mebibytes() {
    run(async {
        let h = harness(|_, _| {});
        let (router, _worker) = router(&h);
        let path = unrouted_deletes_path(h.dir.path());
        let ids: Vec<i64> = (1..=1000).collect();
        let mut sizes = Vec::new();
        for _ in 0..600 {
            router
                .handle(ChatEvent::Deleted {
                    chat_id: None,
                    msg_ids: ids.clone(),
                })
                .await;
            sizes.push(std::fs::metadata(&path).expect("the file").len());
        }
        let largest = sizes.iter().copied().max().expect("sizes");
        assert!(
            largest <= UNROUTED_MAX_BYTES + 1_000,
            "the file grew to {largest}"
        );
        assert!(
            sizes.windows(2).any(|pair| pair[1] < pair[0]),
            "it was cut at least once"
        );
        let text = std::fs::read_to_string(&path).expect("the file");
        assert!(
            text.lines()
                .all(|line| serde_json::from_str::<serde_json::Value>(line).is_ok()),
            "only whole lines"
        );
    });
}

#[test]
fn the_cap_keeps_the_newest_whole_lines_within_a_mebibyte() {
    let dir = tempfile::tempdir().expect("a folder");
    let path = dir.path().join("log.jsonl");
    let lines: Vec<String> = (0..250_000)
        .map(|index| format!("{{\"n\":{index}}}"))
        .collect();
    std::fs::write(&path, lines.join("\n") + "\n").expect("written");
    assert!(std::fs::metadata(&path).expect("meta").len() > UNROUTED_MAX_BYTES);

    assert!(cap_jsonl(&path, UNROUTED_MAX_BYTES, UNROUTED_KEEP_BYTES).expect("capped"));
    let kept = std::fs::read_to_string(&path).expect("read");
    assert!(kept.len() as u64 <= UNROUTED_KEEP_BYTES);
    assert!(kept.starts_with("{\"n\":"), "it starts at a line");
    assert_eq!(kept.lines().last(), Some("{\"n\":249999}"));
    assert!(!cap_jsonl(&path, UNROUTED_MAX_BYTES, UNROUTED_KEEP_BYTES).expect("not again"));
}
