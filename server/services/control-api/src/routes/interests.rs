use std::collections::HashMap;

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use server_common::api::{Accepted, AddInterestExample, InterestTopicView, InterestsView};

use crate::effective;
use crate::failure::{ApiFailure, ApiResult};
use crate::input::ApiJson;
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
struct InterestsFile {
    #[serde(default)]
    topic: Vec<TopicFile>,
}

#[derive(Debug, Deserialize)]
struct TopicFile {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    positive: Vec<String>,
    #[serde(default)]
    negative: Vec<String>,
}

async fn read_file(state: &AppState) -> Result<InterestsFile, ApiFailure> {
    let path = state.env.paths.interests_toml();
    match tokio::fs::read_to_string(&path).await {
        Ok(text) => toml::from_str(&text)
            .map_err(|_| ApiFailure::conflict("interests.toml could not be parsed")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(InterestsFile::default()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) async fn get_interests(State(state): State<AppState>) -> ApiResult<InterestsView> {
    let file = read_file(&state).await?;
    let learned: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT topic, polarity, count(*) FROM interest_examples WHERE source = 'feedback' GROUP BY topic, polarity",
    )
    .fetch_all(&state.pool)
    .await?;
    let counts: HashMap<(String, String), i64> = learned
        .into_iter()
        .map(|(topic, polarity, count)| ((topic, polarity), count))
        .collect();
    let learned_of = |topic: &str, polarity: &str| {
        let count = counts
            .get(&(topic.to_string(), polarity.to_string()))
            .copied()
            .unwrap_or(0);
        usize::try_from(count).unwrap_or(0)
    };
    let topics = file
        .topic
        .into_iter()
        .map(|topic| InterestTopicView {
            learned_positive: learned_of(&topic.name, "positive"),
            learned_negative: learned_of(&topic.name, "negative"),
            name: topic.name,
            description: topic.description,
            positive: topic.positive,
            negative: topic.negative,
        })
        .collect();
    Ok(Json(InterestsView {
        threshold: effective::load(&state).await?.relevance_threshold,
        topics,
    }))
}

/// Stores an example from a feedback button. Its vector stays empty: the enricher embeds it.
pub(crate) async fn add_example(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<AddInterestExample>,
) -> ApiResult<Accepted> {
    if !matches!(body.polarity.as_str(), "positive" | "negative") {
        return Err(ApiFailure::bad_request(
            "polarity is `positive` or `negative`",
        ));
    }
    let text = body.text.trim();
    if !(3..=500).contains(&text.chars().count()) {
        return Err(ApiFailure::bad_request(
            "the example is 3 to 500 characters",
        ));
    }
    let file = read_file(&state).await?;
    if !file.topic.iter().any(|topic| topic.name == body.topic) {
        return Err(ApiFailure::not_found("no such topic in interests.toml"));
    }
    let done = sqlx::query(
        "INSERT INTO interest_examples (topic, polarity, text, source) VALUES ($1, $2, $3, 'feedback')
         ON CONFLICT (topic, polarity, text) DO NOTHING",
    )
    .bind(&body.topic)
    .bind(&body.polarity)
    .bind(text)
    .execute(&state.pool)
    .await?;
    let detail = if done.rows_affected() == 1 {
        "added"
    } else {
        "already present"
    };
    Ok(Json(Accepted {
        accepted: true,
        detail: Some(detail.to_string()),
        job_id: None,
    }))
}
