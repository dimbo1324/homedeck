use pretty_assertions::assert_eq;
use server_common::api::{ChainState, SpendingReport, SpendingStatus};
use server_common::config::SpendingConfig;
use server_common::events::AlertLevel;

use super::decision::{Action, Memory, decide, tokens_ru};
use super::read::{ChainDay, ModelDay, assemble, chain_state, status_of};
use super::week::summarise;

fn paid(limit: u64) -> SpendingConfig {
    SpendingConfig {
        paid_aliases: vec!["smart".into()],
        daily_tokens: limit,
        ..SpendingConfig::default()
    }
}

fn model(alias: &str, name: &str, tokens_in: i64, tokens_out: i64) -> ModelDay {
    ModelDay {
        alias: alias.into(),
        model: name.into(),
        calls: 2,
        tokens_in,
        tokens_out,
        estimated_calls: 0,
        estimated_tokens: 0,
    }
}

fn chain(alias: &str) -> ChainDay {
    ChainDay {
        alias: alias.into(),
        ..ChainDay::default()
    }
}

fn report_with(
    config: &SpendingConfig,
    models: &[ModelDay],
    chains: &[ChainDay],
) -> SpendingReport {
    assemble(
        config,
        "2026-12-21T12:00:00Z".parse().unwrap(),
        "2026-12-21",
        "UTC",
        models,
        chains,
    )
}

#[test]
fn a_status_follows_the_limit_and_the_warning_percent() {
    let config = paid(1000);
    assert_eq!(status_of(&config, "small", 99_999), SpendingStatus::Free);
    assert_eq!(status_of(&config, "smart", 0), SpendingStatus::Ok);
    assert_eq!(status_of(&config, "smart", 799), SpendingStatus::Ok);
    assert_eq!(status_of(&config, "smart", 800), SpendingStatus::Warning);
    assert_eq!(status_of(&config, "smart", 999), SpendingStatus::Warning);
    assert_eq!(
        status_of(&config, "smart", 1000),
        SpendingStatus::LimitReached
    );
    assert_eq!(
        status_of(&paid(0), "smart", 10_000_000),
        SpendingStatus::Unlimited
    );
}

#[test]
fn the_report_sums_the_models_of_an_alias_and_names_the_paid_ones_without_use() {
    let config = SpendingConfig {
        paid_aliases: vec!["smart".into(), "small".into()],
        daily_tokens: 1000,
        ..SpendingConfig::default()
    };
    let models = [
        model("smart", "gemini", 300, 100),
        model("smart", "groq", 200, 50),
    ];
    let mut refused = chain("smart");
    refused.refused = 4;
    let report = report_with(&config, &models, &[refused]);
    let names: Vec<&str> = report
        .aliases
        .iter()
        .map(|line| line.alias.as_str())
        .collect();
    assert_eq!(names, ["small", "smart"]);
    let smart = report
        .aliases
        .iter()
        .find(|line| line.alias == "smart")
        .unwrap();
    assert_eq!(
        (smart.tokens_in, smart.tokens_out, smart.calls),
        (500, 150, 4)
    );
    assert_eq!(smart.percent, Some(65.0));
    assert_eq!(smart.status, SpendingStatus::Ok);
    assert_eq!(smart.refused, 4);
    assert_eq!(smart.models.len(), 2);
    let small = report
        .aliases
        .iter()
        .find(|line| line.alias == "small")
        .unwrap();
    assert_eq!(small.tokens_in + small.tokens_out, 0);
    assert_eq!(small.status, SpendingStatus::Ok);
}

#[test]
fn a_free_alias_is_counted_without_a_limit_or_a_percent() {
    let report = report_with(
        &SpendingConfig::default(),
        &[model("smart", "m", 5, 5)],
        &[],
    );
    let line = &report.aliases[0];
    assert_eq!((line.paid, line.limit, line.percent), (false, None, None));
    assert_eq!(line.status, SpendingStatus::Free);
}

#[test]
fn a_chain_is_bad_only_while_nothing_clean_came_after_the_trouble() {
    let mut row = chain("smart");
    assert_eq!(chain_state(&row), ChainState::Ok);
    row.exhausted = 2;
    row.last_exhausted_s = Some(100);
    assert_eq!(chain_state(&row), ChainState::Exhausted);
    row.clean = 1;
    row.last_clean_s = Some(99);
    assert_eq!(chain_state(&row), ChainState::Exhausted);
    row.last_clean_s = Some(101);
    assert_eq!(chain_state(&row), ChainState::Ok);
    row.degraded = 1;
    row.last_degraded_s = Some(150);
    assert_eq!(chain_state(&row), ChainState::Degraded);
}

#[test]
fn a_local_alias_has_no_chain_figure() {
    let mut local = chain("smart-local");
    local.degraded = 3;
    local.last_degraded_s = Some(5);
    let report = report_with(&SpendingConfig::default(), &[], &[local]);
    assert!(report.chains.is_empty());
}

fn limit_reached_report() -> SpendingReport {
    report_with(&paid(1000), &[model("smart", "m", 900, 200)], &[])
}

fn warning_report() -> SpendingReport {
    report_with(&paid(1000), &[model("smart", "m", 700, 150)], &[])
}

#[test]
fn a_warning_is_due_once_and_a_limit_once_each_day() {
    let mut memory = Memory::default().rolled("2026-12-21");
    let due = decide(&warning_report(), &memory);
    assert_eq!(due.len(), 1);
    assert!(matches!(due[0], Action::Warn { .. }));
    memory.remember(&due[0]);
    assert!(decide(&warning_report(), &memory).is_empty());

    let due = decide(&limit_reached_report(), &memory);
    assert_eq!(due.len(), 1);
    assert!(matches!(
        due[0],
        Action::Limit {
            used: 1100,
            limit: 1000,
            ..
        }
    ));
    memory.remember(&due[0]);
    assert!(decide(&limit_reached_report(), &memory).is_empty());
}

#[test]
fn a_limit_reached_before_any_warning_is_told_as_the_limit_alone() {
    let memory = Memory::default().rolled("2026-12-21");
    let due = decide(&limit_reached_report(), &memory);
    assert_eq!(due.len(), 1);
    let mut after = memory.clone();
    after.remember(&due[0]);
    assert!(after.warned.contains("smart") && after.limited.contains("smart"));
}

#[test]
fn the_next_day_tells_again_what_was_told_once() {
    let mut memory = Memory::default().rolled("2026-12-21");
    memory.remember(&decide(&limit_reached_report(), &memory)[0]);
    let tomorrow = memory.rolled("2026-12-22");
    assert_eq!(decide(&limit_reached_report(), &tomorrow).len(), 1);
}

#[test]
fn a_paid_alias_without_a_limit_never_alerts() {
    let report = report_with(&paid(0), &[model("smart", "m", 9_000_000, 0)], &[]);
    assert!(decide(&report, &Memory::default()).is_empty());
}

fn bad_chain(exhausted: bool) -> ChainDay {
    let mut row = chain("small");
    if exhausted {
        row.exhausted = 3;
        row.last_exhausted_s = Some(10);
    } else {
        row.degraded = 3;
        row.last_degraded_s = Some(10);
    }
    row
}

#[test]
fn a_running_out_chain_is_told_once_a_day_and_its_recovery_once() {
    let config = SpendingConfig::default();
    let mut memory = Memory::default().rolled("2026-12-21");
    let bad = report_with(&config, &[], &[bad_chain(true)]);
    let due = decide(&bad, &memory);
    assert_eq!(due.len(), 1);
    assert!(matches!(
        due[0],
        Action::ChainWorse {
            exhausted: true,
            ..
        }
    ));
    assert_eq!(due[0].level(), AlertLevel::Warning);
    memory.remember(&due[0]);
    assert!(decide(&bad, &memory).is_empty());

    let mut recovered_row = bad_chain(true);
    recovered_row.clean = 1;
    recovered_row.last_clean_s = Some(50);
    let recovered = report_with(&config, &[], &[recovered_row]);
    let due = decide(&recovered, &memory);
    assert_eq!(
        due,
        vec![Action::ChainRecovered {
            alias: "small".into()
        }]
    );
    assert_eq!(due[0].level(), AlertLevel::Info);
    memory.remember(&due[0]);
    assert!(decide(&recovered, &memory).is_empty());
}

#[test]
fn a_degraded_chain_is_told_like_an_exhausted_one_with_its_own_state() {
    let report = report_with(&SpendingConfig::default(), &[], &[bad_chain(false)]);
    let due = decide(&report, &Memory::default());
    assert_eq!(due[0].details()["state"], "degraded");
    assert_eq!(due[0].code(), "models_exhausted");
}

#[test]
fn nothing_is_recovered_that_was_never_announced() {
    let mut row = chain("small");
    row.clean = 9;
    row.last_clean_s = Some(5);
    let report = report_with(&SpendingConfig::default(), &[], &[row]);
    assert!(decide(&report, &Memory::default()).is_empty());
}

#[test]
fn a_recovery_is_told_the_day_after_the_chain_ran_out() {
    let mut memory = Memory::default().rolled("2026-12-21");
    memory.remember(&Action::ChainWorse {
        alias: "small".into(),
        exhausted: true,
    });
    let memory = memory.rolled("2026-12-22");
    assert!(memory.chain_open.contains("small") && memory.chain_told.is_empty());
    let mut row = chain("small");
    row.clean = 1;
    row.last_clean_s = Some(1);
    let report = report_with(&SpendingConfig::default(), &[], &[row]);
    assert_eq!(decide(&report, &memory).len(), 1);
}

#[test]
fn an_alert_names_the_alias_and_carries_numbers_but_nothing_private() {
    let action = Action::Limit {
        alias: "smart".into(),
        used: 1_234_567,
        limit: 1_000_000,
    };
    assert_eq!(action.level(), AlertLevel::Critical);
    assert_eq!(action.code(), "spending_limit");
    assert_eq!(action.details()["subject"], "smart");
    let text = action.text();
    assert!(
        text.contains("smart") && text.contains("1\u{a0}234\u{a0}567"),
        "{text}"
    );
}

#[test]
fn tokens_are_written_in_groups_of_three() {
    for (value, text) in [
        (0, "0"),
        (999, "999"),
        (1000, "1\u{a0}000"),
        (400_000, "400\u{a0}000"),
        (12_345_678, "12\u{a0}345\u{a0}678"),
    ] {
        assert_eq!(tokens_ru(value), text);
    }
}

#[test]
fn the_week_counts_days_at_the_limit_and_days_in_the_warning_band() {
    let config = paid(1000);
    let days: Vec<(String, String, i64)> = [
        ("2026-12-15", "smart", 1200),
        ("2026-12-16", "smart", 1000),
        ("2026-12-17", "smart", 850),
        ("2026-12-18", "smart", 100),
        ("2026-12-18", "small", 99_999),
    ]
    .iter()
    .map(|(day, alias, tokens)| ((*day).into(), (*alias).into(), *tokens))
    .collect();
    let chains = vec![("smart".to_string(), 7, 2, 1)];
    let weeks = summarise(&config, &days, &chains);
    let smart = weeks.iter().find(|week| week.alias == "smart").unwrap();
    assert_eq!(smart.tokens, 3150);
    assert_eq!((smart.days_at_limit, smart.days_warned), (2, 1));
    assert_eq!((smart.refused, smart.degraded, smart.exhausted), (7, 2, 1));
    let small = weeks.iter().find(|week| week.alias == "small").unwrap();
    assert_eq!((small.days_at_limit, small.days_warned), (0, 0));
}
