use pretty_assertions::assert_eq;
use proptest::prelude::*;

use super::*;
use crate::reports::figures::bucket_of;

const WEEK: &str = "2026-12-15";
const HISTORY: &str = "2026-11-17";
const THIS: &str = "2026-12-18";
const PREVIOUS: &str = "2026-12-01";
const ANCIENT: &str = "2026-11-01";

fn sums(durations: &[u64]) -> Sums {
    let mut sums = Sums::default();
    for duration in durations {
        let value = i64::try_from(*duration).expect("small");
        sums.count += 1;
        sums.total_ms += value;
        sums.max_ms = sums.max_ms.max(value);
        sums.buckets[bucket_of(*duration)] += 1;
    }
    sums
}

fn runs(count: usize, ms: u64) -> Sums {
    sums(&vec![ms; count])
}

fn row(day: &str, process: &str, label: &str, outcome: &str, sums: Sums) -> (Key, Sums) {
    (
        Key {
            day: day.to_string(),
            service: "svc".to_string(),
            process: process.to_string(),
            label: label.to_string(),
            outcome: outcome.to_string(),
        },
        sums,
    )
}

fn input(figures: &[(Key, Sums)], enough_history: bool) -> Input<'_> {
    Input {
        figures,
        week_start: WEEK,
        history_start: HISTORY,
        enough_history,
        preset_catalog: None,
    }
}

fn names(list: &[NameCount]) -> Vec<(&str, i64)> {
    list.iter()
        .map(|entry| (entry.name.as_str(), entry.count))
        .collect()
}

#[test]
fn a_day_belongs_to_this_week_the_four_before_or_to_neither() {
    let figures: Vec<(Key, Sums)> = Vec::new();
    let input = input(&figures, true);
    let key = |day: &str| row(day, "p", "", "ok", Sums::default()).0;
    assert!(input.period(&key("2026-12-21")) == Some(Period::This));
    assert!(input.period(&key("2026-12-15")) == Some(Period::This));
    assert!(input.period(&key("2026-12-14")) == Some(Period::Previous));
    assert!(input.period(&key("2026-11-17")) == Some(Period::Previous));
    assert!(input.period(&key("2026-11-16")).is_none());
}

#[test]
fn a_process_needs_five_runs_this_week_to_be_measured() {
    let few = vec![row(THIS, "tools.call", "tool=search", "ok", runs(4, 100))];
    assert!(speeds(&input(&few, true)).slowest.is_empty());
    let enough = vec![row(THIS, "tools.call", "tool=search", "ok", runs(5, 100))];
    let measured = speeds(&input(&enough, true));
    assert_eq!(
        measured.slowest,
        vec![ProcessSpeed {
            process: "tools.call".into(),
            label: "tool=search".into(),
            runs: 5,
            p50_ms: 100,
            p95_ms: 100,
            previous_p95_ms: None,
            ratio: None,
        }]
    );
    assert!(measured.slower.is_empty());
}

#[test]
fn a_process_four_times_slower_than_before_is_named_with_its_ratio() {
    let figures = vec![
        row(THIS, "tools.call", "tool=search", "ok", runs(10, 400)),
        row(PREVIOUS, "tools.call", "tool=search", "ok", runs(12, 100)),
    ];
    let measured = speeds(&input(&figures, true));
    let expected = ProcessSpeed {
        process: "tools.call".into(),
        label: "tool=search".into(),
        runs: 10,
        p50_ms: 400,
        p95_ms: 400,
        previous_p95_ms: Some(100),
        ratio: Some(4.0),
    };
    assert_eq!(measured.slower, vec![expected.clone()]);
    assert_eq!(measured.slowest, vec![expected]);
}

#[test]
fn a_small_slowdown_or_a_small_difference_is_not_slower() {
    let mild = vec![
        row(THIS, "a.mild", "", "ok", runs(10, 500)),
        row(PREVIOUS, "a.mild", "", "ok", runs(12, 400)),
        row(THIS, "b.tiny", "", "ok", runs(10, 90)),
        row(PREVIOUS, "b.tiny", "", "ok", runs(12, 50)),
    ];
    let measured = speeds(&input(&mild, true));
    assert!(measured.slower.is_empty(), "{:?}", measured.slower);
    let tiny = measured
        .slowest
        .iter()
        .find(|speed| speed.process == "b.tiny")
        .expect("measured");
    assert_eq!(tiny.ratio, Some(1.8));
}

#[test]
fn a_comparison_needs_ten_earlier_runs_and_ten_this_week() {
    let thin_history = vec![
        row(THIS, "p.q", "", "ok", runs(10, 1000)),
        row(PREVIOUS, "p.q", "", "ok", runs(9, 100)),
    ];
    let measured = speeds(&input(&thin_history, true));
    assert_eq!(measured.slowest[0].previous_p95_ms, None);
    assert!(measured.slower.is_empty());

    let thin_week = vec![
        row(THIS, "p.q", "", "ok", runs(9, 1000)),
        row(PREVIOUS, "p.q", "", "ok", runs(20, 100)),
    ];
    let measured = speeds(&input(&thin_week, true));
    assert_eq!(measured.slowest[0].previous_p95_ms, Some(100));
    assert!(measured.slower.is_empty());
}

#[test]
fn only_runs_that_ended_ok_and_fall_inside_the_windows_are_timed() {
    let figures = vec![
        row(THIS, "p.q", "", "ok", runs(5, 100)),
        row(THIS, "p.q", "", "failed", runs(50, 60_000)),
        row(THIS, "p.q", "", "skipped", runs(50, 60_000)),
        row(ANCIENT, "p.q", "", "ok", runs(50, 60_000)),
    ];
    let measured = speeds(&input(&figures, true));
    assert_eq!(measured.slowest.len(), 1);
    assert_eq!(measured.slowest[0].runs, 5);
    assert_eq!(measured.slowest[0].p95_ms, 100);
    assert_eq!(measured.slowest[0].previous_p95_ms, None);
}

#[test]
fn the_slowest_come_first_ties_by_name_and_labels_stay_apart() {
    let figures = vec![
        row(THIS, "a.fast", "", "ok", runs(5, 50)),
        row(THIS, "b.slow", "", "ok", runs(5, 700)),
        row(THIS, "c.mid", "", "ok", runs(5, 200)),
        row(THIS, "d.mid", "", "ok", runs(5, 200)),
        row(THIS, "e.labelled", "kind=x", "ok", runs(5, 100)),
        row(THIS, "e.labelled", "kind=y", "ok", runs(5, 100)),
    ];
    let order: Vec<(String, String, u64)> = speeds(&input(&figures, true))
        .slowest
        .into_iter()
        .map(|speed| (speed.process, speed.label, speed.p95_ms))
        .collect();
    assert_eq!(
        order,
        vec![
            ("b.slow".to_string(), String::new(), 700),
            ("c.mid".to_string(), String::new(), 200),
            ("d.mid".to_string(), String::new(), 200),
            ("e.labelled".to_string(), "kind=x".to_string(), 100),
            ("e.labelled".to_string(), "kind=y".to_string(), 100),
            ("a.fast".to_string(), String::new(), 50),
        ]
    );
}

#[test]
fn the_list_of_the_slowest_is_cut_to_eight() {
    let figures: Vec<(Key, Sums)> = (0..12)
        .map(|index| row(THIS, &format!("p.n{index}"), "", "ok", runs(5, 10 + index)))
        .collect();
    assert_eq!(speeds(&input(&figures, true)).slowest.len(), TOP);
}

#[test]
fn the_slower_come_by_ratio_biggest_first() {
    let figures = vec![
        row(THIS, "a.two", "", "ok", runs(10, 400)),
        row(PREVIOUS, "a.two", "", "ok", runs(10, 100)),
        row(THIS, "b.ten", "", "ok", runs(10, 3000)),
        row(PREVIOUS, "b.ten", "", "ok", runs(10, 250)),
    ];
    let slower = speeds(&input(&figures, true)).slower;
    let order: Vec<&str> = slower.iter().map(|speed| speed.process.as_str()).collect();
    assert_eq!(order, ["b.ten", "a.two"]);
}

#[test]
fn a_failure_seen_twice_this_week_is_reported_with_its_share_of_the_runs() {
    let figures = vec![
        row(
            THIS,
            "tools.call",
            "tool=search error=timeout",
            "failed",
            runs(3, 5),
        ),
        row(THIS, "tools.call", "tool=search", "ok", runs(7, 5)),
        row(THIS, "tools.call", "tool=other", "skipped", runs(40, 5)),
    ];
    let found = failures(&input(&figures, true));
    let expected = FailureStat {
        process: "tools.call".into(),
        error: "timeout".into(),
        count: 3,
        runs: 10,
        percent: 30.0,
    };
    assert_eq!(found.frequent, vec![expected.clone()]);
    assert_eq!(found.new, vec![expected]);
}

#[test]
fn one_failure_is_not_yet_a_pattern() {
    let figures = vec![
        row(THIS, "tools.call", "error=timeout", "failed", runs(1, 5)),
        row(THIS, "tools.call", "", "ok", runs(20, 5)),
    ];
    let found = failures(&input(&figures, true));
    assert!(found.frequent.is_empty());
    assert!(found.new.is_empty());
}

#[test]
fn a_failure_that_also_happened_before_is_not_new() {
    let figures = vec![
        row(THIS, "tools.call", "error=timeout", "failed", runs(4, 5)),
        row(
            THIS,
            "llm.chat",
            "error=litellm_answered_#",
            "failed",
            runs(2, 5),
        ),
        row(
            PREVIOUS,
            "tools.call",
            "error=timeout",
            "failed",
            runs(1, 5),
        ),
    ];
    let found = failures(&input(&figures, true));
    assert_eq!(found.frequent.len(), 2);
    assert_eq!(found.new.len(), 1);
    assert_eq!(found.new[0].process, "llm.chat");
    assert_eq!(found.new[0].error, "litellm_answered_#");
}

#[test]
fn without_enough_history_nothing_is_called_new() {
    let figures = vec![row(
        THIS,
        "tools.call",
        "error=timeout",
        "failed",
        runs(4, 5),
    )];
    let found = failures(&input(&figures, false));
    assert_eq!(found.frequent.len(), 1);
    assert!(found.new.is_empty());
}

#[test]
fn the_same_process_failing_for_two_reasons_is_two_lines_and_the_share_is_of_all_its_runs() {
    let figures = vec![
        row(THIS, "tools.call", "error=timeout", "failed", runs(3, 5)),
        row(THIS, "tools.call", "error=refused", "failed", runs(2, 5)),
        row(THIS, "tools.call", "", "retry", runs(5, 5)),
        row(THIS, "tools.call", "", "ok", runs(10, 5)),
    ];
    let found = failures(&input(&figures, true));
    let shown: Vec<(&str, i64, i64, f64)> = found
        .frequent
        .iter()
        .map(|stat| (stat.error.as_str(), stat.count, stat.runs, stat.percent))
        .collect();
    assert_eq!(shown, [("timeout", 3, 20, 15.0), ("refused", 2, 20, 10.0)]);
}

#[test]
fn a_failure_with_no_error_kind_has_an_empty_one() {
    let figures = vec![row(THIS, "bot.command", "", "failed", runs(2, 5))];
    let found = failures(&input(&figures, false));
    assert_eq!(found.frequent[0].error, "");
}

#[test]
fn the_failures_are_cut_to_eight_but_new_ones_are_found_before_the_cut() {
    let figures: Vec<(Key, Sums)> = (0..10)
        .map(|index| {
            row(
                THIS,
                &format!("p.n{index}"),
                "",
                "failed",
                runs(2 + index, 5),
            )
        })
        .collect();
    let found = failures(&input(&figures, true));
    assert_eq!(found.frequent.len(), TOP);
    assert_eq!(found.new.len(), TOP);
    assert_eq!(found.frequent[0].process, "p.n9");
}

#[test]
fn the_most_used_tools_are_counted_this_week_and_the_idle_ones_were_used_before() {
    let figures = vec![
        row(THIS, "tools.call", "tool=search_messages", "ok", runs(5, 5)),
        row(THIS, "tools.call", "tool=get_context", "failed", runs(3, 5)),
        row(
            PREVIOUS,
            "tools.call",
            "tool=search_messages",
            "ok",
            runs(2, 5),
        ),
        row(PREVIOUS, "tools.call", "tool=get_stats", "ok", runs(4, 5)),
        row(ANCIENT, "tools.call", "tool=ancient", "ok", runs(4, 5)),
        row(THIS, "bot.command", "tool=not_a_tool", "ok", runs(9, 5)),
    ];
    let ranking = tools(&input(&figures, true));
    assert_eq!(
        names(&ranking.most),
        [("search_messages", 5), ("get_context", 3)]
    );
    assert_eq!(ranking.idle, vec!["get_stats"]);
    assert!(ranking.never.is_empty());
}

#[test]
fn commands_are_the_typed_ones_and_the_buttons_not_the_presets() {
    let figures = vec![
        row(
            THIS,
            "bot.command",
            "kind=command name=help",
            "ok",
            runs(4, 5),
        ),
        row(
            THIS,
            "bot.command",
            "kind=button name=menu",
            "ok",
            runs(6, 5),
        ),
        row(
            THIS,
            "bot.command",
            "kind=preset name=week_report preset=week_report",
            "ok",
            runs(9, 5),
        ),
        row(
            THIS,
            "bot.command",
            "kind=text name=question",
            "ok",
            runs(30, 5),
        ),
        row(
            PREVIOUS,
            "bot.command",
            "kind=command name=status",
            "ok",
            runs(1, 5),
        ),
        row(
            THIS,
            "tools.call",
            "kind=command name=nope",
            "ok",
            runs(1, 5),
        ),
    ];
    let ranking = commands(&input(&figures, true));
    assert_eq!(names(&ranking.most), [("menu", 6), ("help", 4)]);
    assert_eq!(ranking.idle, vec!["status"]);
}

#[test]
fn presets_are_ranked_and_a_catalog_names_those_never_used() {
    let figures = vec![
        row(
            THIS,
            "bot.command",
            "kind=preset name=week_report preset=week_report",
            "ok",
            runs(9, 5),
        ),
        row(
            PREVIOUS,
            "bot.command",
            "kind=preset preset=topics",
            "ok",
            runs(2, 5),
        ),
        row(
            THIS,
            "bot.command",
            "kind=command name=help",
            "ok",
            runs(3, 5),
        ),
    ];
    let catalog = vec![
        "week_report".to_string(),
        "topics".to_string(),
        "trends".to_string(),
        "digest".to_string(),
    ];
    let mut with_catalog = input(&figures, true);
    with_catalog.preset_catalog = Some(catalog.as_slice());
    let ranking = presets(&with_catalog);
    assert_eq!(names(&ranking.most), [("week_report", 9)]);
    assert_eq!(ranking.idle, vec!["topics"]);
    assert_eq!(ranking.never, vec!["trends", "digest"]);

    let without = presets(&input(&figures, true));
    assert!(without.never.is_empty());
}

#[test]
fn a_ranking_is_cut_to_eight_and_ties_go_by_name() {
    let figures: Vec<(Key, Sums)> = (0..11)
        .map(|index| {
            row(
                THIS,
                "tools.call",
                &format!("tool=t{index:02}"),
                "ok",
                runs(3, 5),
            )
        })
        .collect();
    let ranking = tools(&input(&figures, true));
    assert_eq!(ranking.most.len(), TOP);
    assert_eq!(ranking.most[0].name, "t00");
    assert_eq!(ranking.most[7].name, "t07");
}

#[test]
fn a_model_alias_is_summed_over_its_models_and_outcomes() {
    let this = |model: &str, outcome: &str, sums: Sums| {
        row(
            THIS,
            "llm.chat",
            &format!("alias=smart-cloud model={model}"),
            outcome,
            sums,
        )
    };
    let figures = vec![
        this(
            "gemini/a",
            "ok",
            Sums {
                tokens_in: 800,
                tokens_out: 200,
                ..runs(8, 800)
            },
        ),
        this(
            "gemini/b",
            "ok",
            Sums {
                tokens_in: 100,
                tokens_out: 50,
                ..runs(2, 3000)
            },
        ),
        this("gemini/a", "failed", runs(1, 100)),
        this("gemini/a", "retry", runs(2, 100)),
        row(
            PREVIOUS,
            "llm.chat",
            "alias=smart-cloud model=gemini/a",
            "ok",
            Sums {
                tokens_in: 4000,
                ..runs(5, 100)
            },
        ),
    ];
    assert_eq!(
        models(&input(&figures, true)),
        vec![ModelWeek {
            alias: "smart-cloud".into(),
            calls: 13,
            failed: 1,
            fallbacks: 2,
            tokens_in: 900,
            tokens_out: 250,
            p50_ms: 1000,
            p95_ms: 3000,
            previous_tokens: Some(1000),
        }]
    );
}

#[test]
fn an_alias_that_was_silent_this_week_or_has_no_name_is_not_listed() {
    let figures = vec![
        row(
            PREVIOUS,
            "llm.chat",
            "alias=old-alias model=m",
            "ok",
            runs(5, 100),
        ),
        row(THIS, "llm.chat", "model=nameless", "ok", runs(5, 100)),
        row(
            THIS,
            "tools.call",
            "alias=wrong-process",
            "ok",
            runs(5, 100),
        ),
    ];
    assert!(models(&input(&figures, true)).is_empty());
}

#[test]
fn models_come_by_tokens_and_no_earlier_use_means_no_comparison() {
    let figures = vec![
        row(
            THIS,
            "llm.chat",
            "alias=small model=m",
            "ok",
            Sums {
                tokens_in: 10,
                ..runs(1, 100)
            },
        ),
        row(
            THIS,
            "llm.chat",
            "alias=big model=m",
            "ok",
            Sums {
                tokens_in: 5000,
                tokens_out: 5000,
                ..runs(1, 100)
            },
        ),
        row(
            THIS,
            "llm.chat",
            "alias=also-small model=m",
            "ok",
            Sums {
                tokens_in: 10,
                ..runs(1, 100)
            },
        ),
    ];
    let weeks = models(&input(&figures, true));
    let order: Vec<&str> = weeks.iter().map(|week| week.alias.as_str()).collect();
    assert_eq!(order, ["big", "also-small", "small"]);
    assert!(weeks.iter().all(|week| week.previous_tokens.is_none()));
    assert!(weeks.iter().all(|week| week.fallbacks == 0));
}

fn arbitrary_rows() -> impl Strategy<Value = Vec<(Key, Sums)>> {
    proptest::collection::vec(
        (
            prop_oneof![Just(THIS), Just(PREVIOUS), Just(ANCIENT)],
            prop_oneof![Just("tools.call"), Just("llm.chat"), Just("bot.command")],
            prop_oneof![
                Just(""),
                Just("error=timeout"),
                Just("tool=a"),
                Just("alias=x model=m")
            ],
            prop_oneof![Just("ok"), Just("failed"), Just("skipped"), Just("retry")],
            proptest::collection::vec(0u64..20_000, 1..15),
        ),
        0..30,
    )
    .prop_map(|rows| {
        rows.into_iter()
            .map(|(day, process, label, outcome, durations)| {
                row(day, process, label, outcome, sums(&durations))
            })
            .collect()
    })
}

proptest! {
    #[test]
    fn the_speeds_are_sorted_measured_and_consistent(rows in arbitrary_rows(), enough in any::<bool>()) {
        let measured = speeds(&input(&rows, enough));
        prop_assert!(measured.slowest.len() <= TOP);
        prop_assert!(measured.slower.len() <= TOP);
        prop_assert!(measured.slowest.windows(2).all(|pair| pair[0].p95_ms >= pair[1].p95_ms));
        for speed in measured.slowest.iter().chain(measured.slower.iter()) {
            prop_assert!(speed.runs >= MIN_RUNS_THIS);
            prop_assert!(speed.p50_ms <= speed.p95_ms);
        }
        for speed in &measured.slower {
            prop_assert!(speed.ratio.expect("a ratio") >= SLOWER_RATIO);
            prop_assert!(speed.runs >= MIN_RUNS_COMPARED);
        }
    }

    #[test]
    fn the_failures_are_counted_within_the_runs_and_new_only_with_history(
        rows in arbitrary_rows(),
        enough in any::<bool>(),
    ) {
        let found = failures(&input(&rows, enough));
        prop_assert!(found.frequent.len() <= TOP);
        prop_assert!(found.new.len() <= TOP);
        let counted = found.frequent.iter().all(|stat| {
            stat.count >= MIN_FAILURES && stat.count <= stat.runs && (0.0..=100.0).contains(&stat.percent)
        });
        prop_assert!(counted);
        prop_assert!(found.frequent.windows(2).all(|pair| pair[0].count >= pair[1].count));
        if !enough {
            prop_assert!(found.new.is_empty());
        }
    }

    #[test]
    fn a_ranking_is_sorted_and_holds_only_names_of_its_own_process(rows in arbitrary_rows()) {
        let ranking = tools(&input(&rows, true));
        prop_assert!(ranking.most.len() <= TOP);
        let sorted = ranking.most.windows(2).all(|pair| {
            pair[0].count > pair[1].count
                || (pair[0].count == pair[1].count && pair[0].name < pair[1].name)
        });
        prop_assert!(sorted);
        prop_assert!(ranking.most.iter().all(|entry| entry.name == "a"));
        prop_assert!(ranking.idle.iter().all(|name| name == "a"));
        let now: i64 = ranking.most.iter().map(|entry| entry.count).sum();
        let expected: i64 = rows
            .iter()
            .filter(|(key, _)| key.process == "tools.call" && key.label == "tool=a" && key.day.as_str() >= WEEK)
            .map(|(_, sums)| sums.count)
            .sum();
        prop_assert_eq!(now, expected);
    }
}
