use super::{USAGE_SQL, hours_for};

#[test]
fn a_day_is_24_hours_and_a_week_168() {
    assert_eq!(hours_for("day"), Some(24));
    assert_eq!(hours_for("week"), Some(168));
}

#[test]
fn any_other_period_is_refused() {
    for period in ["month", "", "Day", "24h", "week "] {
        assert_eq!(hours_for(period), None, "{period}");
    }
}

#[test]
fn the_query_reads_litellms_spend_log_by_provider_and_model_group() {
    for needle in [
        "\"LiteLLM_SpendLogs\"",
        "\"startTime\"",
        "custom_llm_provider",
        "model_group",
        "prompt_tokens",
        "completion_tokens",
        "GROUP BY 1, 2",
        "ORDER BY requests DESC",
    ] {
        assert!(USAGE_SQL.contains(needle), "{needle}");
    }
}

#[test]
fn the_window_is_bound_as_two_utc_instants() {
    assert!(USAGE_SQL.contains("$1::timestamptz AT TIME ZONE 'UTC'"));
    assert!(USAGE_SQL.contains("$2::timestamptz AT TIME ZONE 'UTC'"));
    assert!(!USAGE_SQL.contains("$3"));
}

#[test]
fn failures_are_counted_from_the_status_in_the_metadata() {
    assert!(USAGE_SQL.contains("metadata->>'status' = 'failure'"));
}
