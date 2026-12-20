//! The statements of `store` are exercised against a real database in `it`.

use super::*;

#[test]
fn the_upsert_never_replaces_a_finished_text_by_a_failure_or_a_deferral() {
    assert!(UPSERT_STATE.contains(
        "CASE WHEN EXCLUDED.status = 'done' THEN EXCLUDED.text ELSE message_media.text END"
    ));
    assert!(
        UPSERT_STATE
            .contains("attempts = message_media.attempts + CASE WHEN EXCLUDED.status = 'failed'")
    );
}
