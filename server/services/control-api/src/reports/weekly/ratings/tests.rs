use proptest::prelude::*;

use super::*;

fn row(alias: &str, cached: bool, this_week: bool, up: i64, down: i64) -> RatingRow {
    RatingRow {
        alias: alias.to_string(),
        cached,
        this_week,
        up,
        down,
    }
}

#[test]
fn the_share_is_the_good_part_of_what_was_rated() {
    assert_eq!(share(3, 1), Some(75.0));
    assert_eq!(share(0, 4), Some(0.0));
    assert_eq!(share(5, 0), Some(100.0));
    assert_eq!(share(0, 0), None);
}

#[test]
fn a_week_without_ratings_has_no_share_and_no_groups() {
    let week = tally(&[], 12);
    assert_eq!((week.up, week.down, week.answers), (0, 0, 12));
    assert_eq!(week.good_percent, None);
    assert_eq!(week.previous_good_percent, None);
    assert!(week.groups.is_empty());
}

#[test]
fn this_week_is_counted_against_the_week_before_and_by_alias_and_cache() {
    let rows = [
        row("smart", false, true, 6, 2),
        row("none", true, true, 3, 1),
        row("smart", false, false, 4, 4),
        row("small", false, true, 0, 1),
    ];
    let week = tally(&rows, 30);
    assert_eq!((week.up, week.down), (9, 4));
    assert_eq!(week.good_percent, Some(900.0 / 13.0));
    assert_eq!((week.previous_up, week.previous_down), (4, 4));
    assert_eq!(week.previous_good_percent, Some(50.0));
    let groups: Vec<(&str, bool, i64, i64)> = week
        .groups
        .iter()
        .map(|g| (g.alias.as_str(), g.cached, g.up, g.down))
        .collect();
    assert_eq!(
        groups,
        [
            ("smart", false, 6, 2),
            ("none", true, 3, 1),
            ("small", false, 0, 1)
        ]
    );
    assert_eq!(week.groups[0].good_percent, Some(75.0));
    assert_eq!(week.groups[2].good_percent, Some(0.0));
}

#[test]
fn the_same_alias_cached_and_not_are_two_groups() {
    let week = tally(
        &[
            row("smart", false, true, 1, 0),
            row("smart", true, true, 0, 1),
        ],
        2,
    );
    assert_eq!(week.groups.len(), 2);
}

#[test]
fn counts_never_overflow() {
    let week = tally(
        &[
            row("a", false, true, i64::MAX, 5),
            row("a", false, true, 7, 0),
        ],
        0,
    );
    assert_eq!(week.up, i64::MAX);
}

proptest! {
    #[test]
    fn the_groups_add_up_to_the_week(
        rows in prop::collection::vec(
            ("[a-c]", any::<bool>(), any::<bool>(), 0..1000_i64, 0..1000_i64),
            0..20
        )
    ) {
        let rows: Vec<RatingRow> = rows
            .into_iter()
            .map(|(alias, cached, this_week, up, down)| row(&alias, cached, this_week, up, down))
            .collect();
        let week = tally(&rows, 0);
        prop_assert_eq!(week.groups.iter().map(|g| g.up).sum::<i64>(), week.up);
        prop_assert_eq!(week.groups.iter().map(|g| g.down).sum::<i64>(), week.down);
        for group in &week.groups {
            if let Some(percent) = group.good_percent {
                prop_assert!((0.0..=100.0).contains(&percent));
            }
        }
        if let Some(percent) = week.good_percent {
            prop_assert!((0.0..=100.0).contains(&percent));
        }
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_weekly_load_reads_the_ratings_of_two_weeks_from_the_database() {
    let harness = crate::integration::Harness::start().await;
    let db = harness.state.pool.clone();
    sqlx::query("INSERT INTO agent_conversations (id, actor) VALUES ('c', 'test')")
        .execute(&db)
        .await
        .unwrap();
    let mut ids = Vec::new();
    for (n, alias, cached) in [
        (1, Some("smart"), false),
        (2, None, true),
        (3, Some("smart"), false),
    ] {
        let (id,): (i64,) = sqlx::query_as(
            "INSERT INTO agent_turns (conversation_id, n, role, content, alias, cached)
             VALUES ('c', $1, 'assistant', 'a', $2, $3) RETURNING id",
        )
        .bind(n)
        .bind(alias)
        .bind(cached)
        .fetch_one(&db)
        .await
        .unwrap();
        ids.push(id);
    }
    for (id, rating, age_days) in [(ids[0], 1_i16, 1), (ids[1], -1, 2), (ids[2], 1, 10)] {
        sqlx::query(
            "INSERT INTO answer_ratings (answer_id, rating, rated_at)
             VALUES ($1, $2, now() - make_interval(days => $3))",
        )
        .bind(id)
        .bind(rating)
        .bind(age_days)
        .execute(&db)
        .await
        .unwrap();
    }
    let week = load(&db, Timestamp::now()).await.unwrap();
    assert_eq!((week.up, week.down), (1, 1));
    assert_eq!((week.previous_up, week.previous_down), (1, 0));
    assert_eq!(week.answers, 3);
    assert_eq!(week.groups.len(), 2);
}
