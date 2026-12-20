mod support;

use serde_json::{Value, json};
use server_tools::ToolError;

fn refs(value: &Value) -> Vec<String> {
    value["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["ref"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn keyword_search_finds_words_folds_accents_and_respects_the_period() {
    let world = support::start(true).await;
    let all = world
        .call(
            "search_messages",
            json!({ "query": "tasa interés", "sort": "newest" }),
        )
        .await;
    let found = refs(&all);
    for expected in ["[c:1:1]", "[c:1:4]", "[c:3:1]"] {
        assert!(
            found.contains(&expected.to_string()),
            "{expected} in {found:?}"
        );
    }

    let december = world
        .call(
            "search_messages",
            json!({ "query": "tasa interés", "period": "2026-12-01..2026-12-31" }),
        )
        .await;
    assert!(!refs(&december).contains(&"[c:1:4]".to_string()));
    assert!(refs(&december).contains(&"[c:1:1]".to_string()));

    let folded = world
        .call("search_messages", json!({ "query": "cedula" }))
        .await;
    assert_eq!(refs(&folded)[0], "[c:1:2]");
    assert!(
        folded["hits"][0]["snippet"]
            .as_str()
            .unwrap()
            .contains("«Cédula»")
    );
    assert_eq!(folded["hits"][0]["link"], "https://t.me/uy_bancos/2");
    assert_eq!(folded["hits"][0]["link_public"], true);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn phone_numbers_never_appear_in_a_snippet() {
    let world = support::start(true).await;
    let result = world
        .call(
            "search_messages",
            json!({ "query": "bicicleta", "hide_duplicates": false }),
        )
        .await;
    let text = result.to_string();
    assert!(!text.contains("099123456"), "{text}");
    assert!(text.contains("<REDACTED:phone>"));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn copies_are_hidden_by_default_and_counted() {
    let world = support::start(true).await;
    let hidden = world
        .call("search_messages", json!({ "query": "bicicleta" }))
        .await;
    let hits = hidden["hits"].as_array().unwrap();
    let copy_hits: Vec<&Value> = hits.iter().filter(|hit| hit["kind"] == "link").collect();
    assert_eq!(copy_hits.len(), 1, "{hits:?}");
    assert_eq!(copy_hits[0]["ref"], "[c:1:3]");
    assert_eq!(copy_hits[0]["copies"], 1);
    assert_eq!(copy_hits[0]["copy_chats"], 1);

    let shown = world
        .call(
            "search_messages",
            json!({ "query": "bicicleta", "hide_duplicates": false }),
        )
        .await;
    let all = refs(&shown);
    assert!(all.contains(&"[c:1:3]".to_string()) && all.contains(&"[c:2:1]".to_string()));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_misspelled_word_is_found_by_trigrams() {
    let world = support::start(true).await;
    let result = world
        .call("search_messages", json!({ "query": "bicicletta" }))
        .await;
    assert!(
        refs(&result).contains(&"[c:1:3]".to_string()),
        "{:?}",
        refs(&result)
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_fixed_query_vector_finds_the_nearest_message_by_meaning() {
    let world = support::start(true).await;
    let semantic = world
        .call(
            "semantic_search",
            json!({ "question": "anything at all", "k": 3 }),
        )
        .await;
    assert_eq!(refs(&semantic)[0], "[c:1:2]");
    let hybrid = world
        .call("search_messages", json!({ "query": "xyzzyq" }))
        .await;
    assert_eq!(refs(&hybrid)[0], "[c:1:2]");
    assert!(hybrid["notes"].as_array().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn without_the_embedding_service_search_degrades_and_says_so() {
    let world = support::start(false).await;
    let result = world
        .call("search_messages", json!({ "query": "tasa interés" }))
        .await;
    assert!(!refs(&result).is_empty());
    let notes = result["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0]
            .as_str()
            .unwrap()
            .contains("semantic search was unavailable")
    );

    let error = world
        .registry
        .call(&world.ctx(), "semantic_search", json!({ "question": "x" }))
        .await
        .unwrap_err();
    assert!(matches!(error, ToolError::Unavailable(_)));
    assert_eq!(error.code(), "upstream");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_caller_with_a_cloud_model_never_sees_a_local_only_chat() {
    let world = support::start(true).await;
    let cloud = world.ctx().excluding_local_only();

    let search = world
        .call_as(
            &cloud,
            "search_messages",
            json!({ "query": "tasa interés" }),
        )
        .await;
    assert!(!refs(&search).contains(&"[c:3:1]".to_string()));
    assert!(refs(&search).contains(&"[c:1:1]".to_string()));
    let owner = world
        .call("search_messages", json!({ "query": "tasa interés" }))
        .await;
    assert!(refs(&owner).contains(&"[c:3:1]".to_string()));

    let sources = world.call_as(&cloud, "list_sources", json!({})).await;
    let ids: Vec<i64> = sources["chats"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["chat_id"].as_i64().unwrap())
        .collect();
    assert!(!ids.contains(&3) && ids.contains(&1));

    for tool in ["get_context", "get_thread", "get_media_text"] {
        let error = world
            .registry
            .call(&cloud, tool, json!({ "ref": "c:3:1" }))
            .await
            .unwrap_err();
        assert!(matches!(error, ToolError::NotFound(_)), "{tool}");
    }
    let explicit = world
        .registry
        .call(
            &cloud,
            "search_messages",
            json!({ "query": "tasa", "chats": ["Privado"] }),
        )
        .await
        .unwrap();
    assert!(explicit.value["hits"].as_array().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_context_around_a_message_is_in_order_with_the_message_marked() {
    let world = support::start(true).await;
    let result = world
        .call(
            "get_context",
            json!({ "ref": "c:2:2", "before": 1, "after": 1 }),
        )
        .await;
    let messages = result["messages"].as_array().unwrap();
    let order: Vec<&str> = messages
        .iter()
        .map(|m| m["ref"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["[c:2:1]", "[c:2:2]", "[c:2:3]"]);
    assert_eq!(messages[1]["this_message"], true);
    assert!(messages[0].get("this_message").is_none());
    assert_eq!(messages[0]["author"], "u1");
    assert_eq!(messages[2]["author"], "u1");
    assert_eq!(messages[1]["author"], "u2");
    assert_eq!(result["center"], "[c:2:2]");
    assert!(messages.iter().all(|m| m.get("sender_id").is_none()));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_thread_is_the_whole_reply_chain_oldest_first() {
    let world = support::start(true).await;
    let result = world
        .call("get_thread", json!({ "chat": "Casa", "msg_id": 3 }))
        .await;
    let order: Vec<&str> = result["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["ref"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["[c:2:1]", "[c:2:2]", "[c:2:3]"]);
    let missing = world
        .registry
        .call(&world.ctx(), "get_thread", json!({ "ref": "c:2:999" }))
        .await
        .unwrap_err();
    assert!(matches!(missing, ToolError::NotFound(_)));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn statistics_come_from_the_daily_counters_or_from_the_messages() {
    let world = support::start(true).await;
    let by_day = world
        .call(
            "message_stats",
            json!({ "period": "2026-12-01..2026-12-31" }),
        )
        .await;
    assert_eq!(
        by_day["rows"],
        json!([{ "bucket": "2026-12-10", "messages": 3 }, { "bucket": "2026-12-11", "messages": 7 }])
    );
    assert_eq!(by_day["total"], 10);

    let by_chat = world
        .call("message_stats", json!({ "group_by": "chat" }))
        .await;
    assert_eq!(by_chat["rows"][0]["bucket"], "1");
    assert_eq!(by_chat["rows"][0]["messages"], 8);
    assert_eq!(by_chat["rows"][0]["label"], "Bancos UY");

    let matching = world
        .call(
            "message_stats",
            json!({ "query": "interés", "period": "2026-12-01..2026-12-31", "group_by": "day" }),
        )
        .await;
    assert_eq!(
        matching["rows"],
        json!([{ "bucket": "2026-12-10", "messages": 1 }, { "bucket": "2026-12-14", "messages": 1 }])
    );

    let timeline = world
        .call(
            "topic_timeline",
            json!({ "query": "interés", "granularity": "week" }),
        )
        .await;
    assert_eq!(timeline["total"], 3);
    assert!(timeline["peak"]["messages"].as_i64().unwrap() >= 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_sources_list_shows_counts_and_titles() {
    let world = support::start(true).await;
    let result = world.call("list_sources", json!({ "query": "banc" })).await;
    let chats = result["chats"].as_array().unwrap();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0]["title"], "Bancos UY");
    assert_eq!(chats[0]["messages"], 4);
    assert_eq!(chats[0]["tags"], json!(["banks"]));
    let tagged = world
        .call("list_sources", json!({ "tags": ["banks"] }))
        .await;
    assert_eq!(tagged["total"], 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_digest_built_from_a_local_only_chat_is_withheld_from_a_cloud_caller() {
    let world = support::start(true).await;
    for (content, chat) in [("Resumen de bancos", 1), ("Resumen privado", 3)] {
        sqlx::query(
            "INSERT INTO digests (period_from, period_to, target_chat, status, content_md, items, requested_by)
             VALUES (now() - interval '7 days', now(), '@canal', 'draft', $1, $2, 'cli')",
        )
        .bind(content)
        .bind(json!([{ "no": 1, "title": format!("Item {chat}"), "chat_ids": [chat], "removed": false }]))
        .execute(&world.pool)
        .await
        .unwrap();
    }
    let owner = world.call("list_digests", json!({})).await;
    let previews: Vec<&str> = owner["digests"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["preview"].as_str())
        .collect();
    assert_eq!(previews.len(), 2);

    let cloud = world.ctx().excluding_local_only();
    let restricted = world.call_as(&cloud, "list_digests", json!({})).await;
    let digests = restricted["digests"].as_array().unwrap();
    let withheld: Vec<&Value> = digests
        .iter()
        .filter(|d| d["content_withheld"] == true)
        .collect();
    let shown: Vec<&Value> = digests
        .iter()
        .filter(|d| d["content_withheld"] == false)
        .collect();
    assert_eq!(withheld.len(), 1);
    assert!(withheld[0]["preview"].is_null());
    assert!(withheld[0]["item_titles"].as_array().unwrap().is_empty());
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["preview"], "Resumen de bancos");
    assert!(!restricted.to_string().contains("Resumen privado"));
    assert!(!restricted.to_string().contains("Item 3"));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_digest_draft_is_requested_never_built_or_published_by_the_tool() {
    let world = support::start(true).await;
    let result = world
        .call(
            "draft_digest",
            json!({ "target": "@canal", "period": "week" }),
        )
        .await;
    assert_eq!(result["requested"], true);
    assert!(
        result["message"]
            .as_str()
            .unwrap()
            .contains("owner publishes")
    );
    let mut jobs = world.bus.jetstream().get_stream("JOBS").await.unwrap();
    assert_eq!(jobs.info().await.unwrap().state.messages, 1);
    let (digests,): (i64,) = sqlx::query_as("SELECT count(*) FROM digests")
        .fetch_one(&world.pool)
        .await
        .unwrap();
    assert_eq!(digests, 0);
    let (audited,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM audit_log WHERE action = 'digest.draft' AND actor = 'test'",
    )
    .fetch_one(&world.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    let no_target = world
        .registry
        .call(&world.ctx(), "draft_digest", json!({}))
        .await
        .unwrap_err();
    assert!(matches!(no_target, ToolError::InvalidArgs(_)));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn hot_topics_say_so_when_nothing_is_stored_and_fill_titles_when_it_is() {
    let world = support::start(true).await;
    let empty = world
        .call("hot_topics", json!({ "period": "2026-12-13..2026-12-20" }))
        .await;
    assert!(empty["items"].as_array().unwrap().is_empty());
    assert!(empty["note"].as_str().unwrap().contains("no hot topics"));

    sqlx::query("INSERT INTO topics (topic_id, period_from, period_to, label, size) VALUES (5, '2026-12-13T00:00:00Z', '2026-12-20T00:00:00Z', 'Tasas de interés', 12)")
        .execute(&world.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO hot_items (period_from, period_to, item_type, item_id, score, features)
         VALUES ('2026-12-13T00:00:00Z', '2026-12-20T00:00:00Z', 'topic', '5', 3.2, $1)",
    )
    .bind(json!({ "msgs": 40, "authors": 9, "chat_ids": [1], "z_trend": 2.5, "sample_links": ["https://t.me/uy_bancos/1", "https://evil.example/x"] }))
    .execute(&world.pool)
    .await
    .unwrap();
    let hot = world
        .call("hot_topics", json!({ "period": "2026-12-13..2026-12-20" }))
        .await;
    let item = &hot["items"][0];
    assert_eq!(item["title"], "Tasas de interés");
    assert_eq!(item["messages"], 40);
    assert_eq!(item["authors"], 9);
    assert_eq!(item["chats"], json!(["Bancos UY"]));
    assert_eq!(item["sample_links"], json!(["https://t.me/uy_bancos/1"]));

    let scoped = world.ctx().with_scope(Some(vec![2]));
    let hidden = world
        .call_as(
            &scoped,
            "hot_topics",
            json!({ "period": "2026-12-13..2026-12-20" }),
        )
        .await;
    assert!(hidden["items"].as_array().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn attachment_and_link_text_come_in_pages_and_a_stored_summary_is_reused() {
    let world = support::start(true).await;
    sqlx::query("INSERT INTO message_media (chat_id, msg_id, date, type, status, text) VALUES (2, 2, '2026-12-13T10:00:00Z', 'voice', 'done', 'hola esto es una transcripción')")
        .execute(&world.pool)
        .await
        .unwrap();
    let media = world
        .call("get_media_text", json!({ "ref": "c:2:2" }))
        .await;
    assert_eq!(media["type"], "voice");
    assert!(media["text"].as_str().unwrap().contains("transcripción"));
    assert!(media["next_offset"].is_null());
    let none = world
        .registry
        .call(&world.ctx(), "get_media_text", json!({ "ref": "c:2:3" }))
        .await
        .unwrap_err();
    assert!(matches!(none, ToolError::NotFound(_)));

    let url = knowledge_core::urls::normalize("https://x.example/a").unwrap();
    let hash = knowledge_core::urls::url_hash(&url);
    sqlx::query("INSERT INTO links (url_hash, url, domain, status, title, text, summary) VALUES ($1, $2, 'x.example', 'ok', 'Oferta', 'texto de la página', 'Resumen ya hecho')")
        .bind(&hash)
        .bind(&url)
        .execute(&world.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO message_links (chat_id, msg_id, url_hash, date) VALUES (1, 3, $1, '2026-12-12T10:00:00Z')")
        .bind(&hash)
        .execute(&world.pool)
        .await
        .unwrap();
    for args in [
        json!({ "url": "https://x.example/a?utm_source=z" }),
        json!({ "ref": "c:1:3" }),
    ] {
        let page = world.call("get_link_content", args).await;
        assert_eq!(page["pages"][0]["summary"], "Resumen ya hecho");
        assert_eq!(page["pages"][0]["summary_generated_now"], false);
        assert_eq!(page["pages"][0]["title"], "Oferta");
    }
    let unknown = world
        .registry
        .call(
            &world.ctx(),
            "get_link_content",
            json!({ "url": "https://nowhere.example" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(unknown, ToolError::NotFound(_)));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_call_to_a_missing_tool_or_with_bad_arguments_is_a_clear_error() {
    let world = support::start(true).await;
    let ctx = world.ctx();
    let missing = world
        .registry
        .call(&ctx, "publish_digest", json!({}))
        .await
        .unwrap_err();
    assert!(matches!(missing, ToolError::NotFound(_)));
    let bad = world
        .registry
        .call(&ctx, "search_messages", json!({ "limit": "many" }))
        .await
        .unwrap_err();
    assert!(matches!(bad, ToolError::InvalidArgs(_)));
    let query = world
        .registry
        .call(&ctx, "search_messages", json!({ "query": "has:smell" }))
        .await
        .unwrap_err();
    assert!(query.to_string().contains("has:"));
    let period = world
        .call("resolve_period", json!({ "text": "last week" }))
        .await;
    assert!(period["from"].as_str().unwrap() < period["to"].as_str().unwrap());
}
