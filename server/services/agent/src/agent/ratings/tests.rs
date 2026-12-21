use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::*;
use crate::test_support::start;

async fn turns(pool: &PgPool, conversation: &str, alias: Option<&str>, cached: bool) -> (i64, i64) {
    sqlx::query("INSERT INTO agent_conversations (id, actor) VALUES ($1, 'test')")
        .bind(conversation)
        .execute(pool)
        .await
        .unwrap();
    let (question,): (i64,) = sqlx::query_as(
        "INSERT INTO agent_turns (conversation_id, n, role, content) VALUES ($1, 1, 'user', 'q')
         RETURNING id",
    )
    .bind(conversation)
    .fetch_one(pool)
    .await
    .unwrap();
    let (answer,): (i64,) = sqlx::query_as(
        "INSERT INTO agent_turns (conversation_id, n, role, content, model, alias, cached)
         VALUES ($1, 2, 'assistant', 'a', 'test-model', $2, $3) RETURNING id",
    )
    .bind(conversation)
    .bind(alias)
    .bind(cached)
    .fetch_one(pool)
    .await
    .unwrap();
    (question, answer)
}

async fn stored(pool: &PgPool, answer_id: i64) -> Vec<i16> {
    let rows: Vec<(i16,)> =
        sqlx::query_as("SELECT rating FROM answer_ratings WHERE answer_id = $1")
            .bind(answer_id)
            .fetch_all(pool)
            .await
            .unwrap();
    rows.into_iter().map(|(rating,)| rating).collect()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_rating_is_set_changed_and_withdrawn_by_the_same_button() {
    let world = start().await;
    let ratings = Ratings::new(world.pool.clone());
    let (_, answer) = turns(&world.pool, "c-set", Some("smart"), false).await;

    let reply = ratings.rate(answer, RateAction::Up).await.unwrap();
    assert_eq!(reply.rating, Some(Rating::Up));
    assert_eq!(stored(&world.pool, answer).await, vec![1]);

    let reply = ratings.rate(answer, RateAction::Down).await.unwrap();
    assert_eq!(reply.rating, Some(Rating::Down));
    assert_eq!(stored(&world.pool, answer).await, vec![-1]);

    let reply = ratings.rate(answer, RateAction::Down).await.unwrap();
    assert_eq!((reply.answer_id, reply.rating), (answer, None));
    assert_eq!(stored(&world.pool, answer).await, Vec::<i16>::new());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn none_withdraws_whatever_the_rating_was_and_is_harmless_without_one() {
    let world = start().await;
    let ratings = Ratings::new(world.pool.clone());
    let (_, answer) = turns(&world.pool, "c-none", None, true).await;
    assert_eq!(
        ratings
            .rate(answer, RateAction::Withdraw)
            .await
            .unwrap()
            .rating,
        None
    );
    ratings.rate(answer, RateAction::Up).await.unwrap();
    assert_eq!(
        ratings
            .rate(answer, RateAction::Withdraw)
            .await
            .unwrap()
            .rating,
        None
    );
    assert_eq!(stored(&world.pool, answer).await, Vec::<i16>::new());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn only_an_answer_can_be_rated() {
    let world = start().await;
    let ratings = Ratings::new(world.pool.clone());
    let (question, answer) = turns(&world.pool, "c-kinds", Some("smart"), false).await;
    assert!(matches!(
        ratings.rate(question, RateAction::Up).await,
        Err(AgentError::NotFound(_))
    ));
    assert!(matches!(
        ratings.rate(answer + 1000, RateAction::Up).await,
        Err(AgentError::NotFound(_))
    ));
    assert_eq!(stored(&world.pool, question).await, Vec::<i16>::new());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn two_answers_keep_their_own_ratings_and_a_deleted_conversation_takes_its_own() {
    let world = start().await;
    let ratings = Ratings::new(world.pool.clone());
    let (_, first) = turns(&world.pool, "c-one", Some("smart"), false).await;
    let (_, second) = turns(&world.pool, "c-two", Some("small"), false).await;
    ratings.rate(first, RateAction::Up).await.unwrap();
    ratings.rate(second, RateAction::Down).await.unwrap();
    assert_eq!(stored(&world.pool, first).await, vec![1]);
    assert_eq!(stored(&world.pool, second).await, vec![-1]);
    sqlx::query("DELETE FROM agent_conversations WHERE id = 'c-one'")
        .execute(&world.pool)
        .await
        .unwrap();
    assert_eq!(stored(&world.pool, first).await, Vec::<i16>::new());
    assert_eq!(stored(&world.pool, second).await, vec![-1]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn concurrent_presses_leave_one_rating() {
    let world = start().await;
    let ratings = Ratings::new(world.pool.clone());
    let (_, answer) = turns(&world.pool, "c-race", Some("smart"), false).await;
    let presses: Vec<_> = (0..6)
        .map(|index| {
            let ratings = ratings.clone();
            let action = if index % 2 == 0 {
                RateAction::Up
            } else {
                RateAction::Down
            };
            tokio::spawn(async move { ratings.rate(answer, action).await })
        })
        .collect();
    for press in presses {
        press.await.unwrap().unwrap();
    }
    assert!(stored(&world.pool, answer).await.len() <= 1);
}
