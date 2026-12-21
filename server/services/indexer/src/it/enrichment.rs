use jiff::{Span, Timestamp};
use server_common::events::{EnrichDone, LinkResult, MediaRef, MediaType};

use super::harness::{CHAT, Env, message, saved, voice_message};
use crate::enrich::EnrichHandler;

const NOV: &str = "2026-11-30T15:04:05Z";

fn link_result(url: &str, title: &str, status: &str) -> LinkResult {
    let normalized = knowledge_core::urls::normalize(url).unwrap();
    LinkResult {
        url_hash: knowledge_core::urls::url_hash(&normalized),
        url: normalized,
        final_url: None,
        domain: "example.org".into(),
        status: status.into(),
        content_type: Some("text/html".into()),
        title: Some(title.into()),
        text: Some("The zebra population grew. ".repeat(200)),
        lang: Some("en".into()),
        fetched_at: Timestamp::now(),
        extractor: Some("trafilatura".into()),
        error: None,
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_fetched_page_is_stored_for_thirty_days_and_searchable_through_its_message() {
    let env = Env::start(true).await;
    env.write_chat(&[(
        "2026-11_001",
        vec![message(
            3,
            NOV,
            "Read https://example.org/report for details",
        )],
    )]);
    env.pass().await;
    let handler = EnrichHandler::new(env.pool.clone());
    let result = link_result(
        "https://example.org/report",
        "Quarterly pangolin report",
        "ok",
    );
    let fetched = result.fetched_at;

    handler
        .apply(EnrichDone::Link {
            link: result,
            internal: None,
        })
        .await
        .unwrap();

    assert_eq!(
        env.scalar::<String>("SELECT title FROM links").await,
        "Quarterly pangolin report"
    );
    let expires: jiff_sqlx::Timestamp = env.scalar("SELECT expires_at FROM links").await;
    let days = (expires.to_jiff().as_second() - fetched.as_second()) / 86_400;
    assert!((29..=30).contains(&days), "{days}");
    let aux = env
        .scalar::<String>("SELECT aux_text FROM messages WHERE msg_id = 3")
        .await;
    assert!(aux.contains("Quarterly pangolin report"));
    assert!(
        aux.chars().count() <= 2200,
        "only the first ~2000 characters of the page"
    );
    assert!(
        env.scalar::<bool>(
            "SELECT tsv @@ plainto_tsquery('hd_english', 'pangolin') FROM messages WHERE msg_id = 3"
        )
        .await
    );
    assert!(
        env.scalar::<bool>(
            "SELECT tsv @@ plainto_tsquery('hd_english', 'details') FROM messages WHERE msg_id = 3"
        )
        .await
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn applying_the_same_page_twice_changes_nothing_and_an_older_result_loses() {
    let env = Env::start(true).await;
    env.write_chat(&[(
        "2026-11_001",
        vec![message(
            3,
            NOV,
            "Read https://example.org/report for details",
        )],
    )]);
    env.pass().await;
    let handler = EnrichHandler::new(env.pool.clone());
    let newer = link_result("https://example.org/report", "Newer title", "ok");
    let mut older = link_result("https://example.org/report", "Older title", "ok");
    older.fetched_at = newer.fetched_at.checked_sub(Span::new().hours(5)).unwrap();
    handler
        .apply(EnrichDone::Link {
            link: newer.clone(),
            internal: None,
        })
        .await
        .unwrap();
    handler
        .apply(EnrichDone::Link {
            link: newer,
            internal: None,
        })
        .await
        .unwrap();
    handler
        .apply(EnrichDone::Link {
            link: older,
            internal: None,
        })
        .await
        .unwrap();
    assert_eq!(env.scalar::<i64>("SELECT count(*) FROM links").await, 1);
    assert_eq!(
        env.scalar::<String>("SELECT title FROM links").await,
        "Newer title"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_page_that_failed_adds_nothing_to_the_search_text() {
    let env = Env::start(true).await;
    env.write_chat(&[(
        "2026-11_001",
        vec![message(
            3,
            NOV,
            "Read https://example.org/report for details",
        )],
    )]);
    env.pass().await;
    let handler = EnrichHandler::new(env.pool.clone());
    handler
        .apply(EnrichDone::Link {
            link: link_result("https://example.org/report", "Blocked page", "blocked"),
            internal: None,
        })
        .await
        .unwrap();
    assert!(
        env.scalar::<bool>("SELECT aux_text IS NULL FROM messages WHERE msg_id = 3")
            .await
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_internal_link_found_by_the_linker_is_recorded_on_the_message_link() {
    let env = Env::start(true).await;
    env.write_chat(&[(
        "2026-11_001",
        vec![message(3, NOV, "see https://example.org/report")],
    )]);
    env.pass().await;
    let handler = EnrichHandler::new(env.pool.clone());
    let internal = server_common::events::InternalLink {
        chat_id: CHAT,
        msg_id: 1,
    };
    handler
        .apply(EnrichDone::Link {
            link: link_result("https://example.org/report", "t", "ok"),
            internal: Some(internal),
        })
        .await
        .unwrap();
    assert_eq!(
        env.scalar::<i64>("SELECT internal_msg_id FROM message_links WHERE msg_id = 3")
            .await,
        1
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_transcript_is_folded_into_the_message_text_for_search() {
    let env = Env::start(true).await;
    env.write_file("media/2026-11/2.ogg", b"voice bytes");
    env.write_chat(&[(
        "2026-11_001",
        vec![voice_message(2, NOV), saved(2, "media/2026-11/2.ogg", NOV)],
    )]);
    env.pass().await;
    sqlx::query("UPDATE message_media SET text = 'a transcribed mango sentence', status = 'done' WHERE msg_id = 2")
        .execute(&env.pool)
        .await
        .unwrap();
    let handler = EnrichHandler::new(env.pool.clone());
    let media = MediaRef {
        chat_id: CHAT,
        msg_id: 2,
        date: "2026-11-30T15:04:05Z".parse().unwrap(),
        sha256: "x".into(),
        media_type: MediaType::Voice,
    };
    handler
        .apply(EnrichDone::Transcript {
            media,
            model: "m".into(),
            lang: Some("en".into()),
            chars: 28,
        })
        .await
        .unwrap();
    assert!(
        env.scalar::<String>("SELECT aux_text FROM messages WHERE msg_id = 2")
            .await
            .contains("mango")
    );
    assert!(
        env.scalar::<bool>(
            "SELECT tsv @@ plainto_tsquery('hd_simple', 'mango') FROM messages WHERE msg_id = 2"
        )
        .await
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn kinds_the_indexer_does_not_store_are_ignored() {
    let env = Env::start(true).await;
    let handler = EnrichHandler::new(env.pool.clone());
    let done = EnrichDone::Failed {
        stage: "x".into(),
        media: None,
        url_hash: None,
        error: "e".into(),
    };
    handler.apply(done).await.unwrap();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_fetched_page_is_fresh_for_the_days_the_retention_section_names() {
    let env = Env::start(true).await;
    let handler = EnrichHandler::new(env.pool.clone()).with_link_ttl_days(7);
    let result = link_result("https://example.org/week", "A week", "ok");
    let fetched = result.fetched_at;
    handler
        .apply(EnrichDone::Link {
            link: result,
            internal: None,
        })
        .await
        .unwrap();
    let expires: jiff_sqlx::Timestamp = env.scalar("SELECT expires_at FROM links").await;
    let days = (expires.to_jiff().as_second() - fetched.as_second()) / 86_400;
    assert_eq!(days, 7);
}
