use pretty_assertions::assert_eq;
use serde_json::json;

use super::*;

fn morning_report() -> MorningReport {
    serde_json::from_value(json!({
        "at": "2026-12-21T06:00:00Z", "verdict": "look",
        "reasons": [{ "code": "disk_low", "subject": "/data", "value": 7.5 }],
        "services": [{ "service": "bot", "last_heartbeat": null, "state": "down" }],
        "volumes": [],
        "backup": { "last_at": null, "last_bytes": 2048, "last_result": "ok", "kept": 3 },
        "restore_check": { "last_at": null, "ok": null },
        "failures": { "failed_jobs": 0, "alerts": [], "processes": [] },
        "queues": [], "collected": { "messages": 12, "chats": 2 },
        "models_known": true, "models": [], "next_jobs": []
    }))
    .expect("a morning report")
}

#[test]
fn the_same_report_is_plain_for_a_terminal_and_markdown_for_a_note() {
    let zone = TimeZone::UTC;
    assert_eq!(
        morning(&morning_report(), &zone, Style::Plain),
        "Morning report, 2026-12-21 06:00:00 +00:00\nVerdict: look at this\n  - disk_low /data (7.5)\n\n\
         Services\n  bot: down\n\nBackups\n  last - 2.0 KiB ok, kept 3\n  restore check - never run\n\n\
         Failures, 24 h\n  failed jobs: 0\n\nCollected\n  12 messages, 2 chats"
    );
    assert_eq!(
        morning(&morning_report(), &zone, Style::Markdown),
        "# Morning report, 2026-12-21 06:00:00 +00:00\n\nVerdict: look at this\n\n- disk_low /data (7.5)\n\n\
         ## Services\n\n- bot: down\n\n## Backups\n\n- last - 2.0 KiB ok, kept 3\n- restore check - never run\n\n\
         ## Failures, 24 h\n\n- failed jobs: 0\n\n## Collected\n\n- 12 messages, 2 chats"
    );
}

#[test]
fn the_times_are_in_the_zone_asked_for() {
    let zone = TimeZone::fixed(jiff::tz::offset(-3));
    assert!(
        morning(&morning_report(), &zone, Style::Plain)
            .starts_with("Morning report, 2026-12-21 03:00:00 -03:00\n")
    );
}

#[test]
fn a_size_uses_the_largest_unit_that_fits() {
    assert_eq!(bytes(0), "0 B");
    assert_eq!(bytes(1023), "1023 B");
    assert_eq!(bytes(1024), "1.0 KiB");
    assert_eq!(bytes(8_053_063_680), "7.5 GiB");
}
