mod support;

use analytics_service::dups::{DupIndex, keys_for};
use analytics_service::threads;
use knowledge_core::simhash;
use pretty_assertions::assert_eq;
use sqlx::PgPool;
use support::{NewMessage, add_chat, add_message, count, database};

const BASE: &str = "Сегодня в банке открыли счёт нерезиденту без вида на жительство, нужен только паспорт и адрес проживания в Уругвае. \
Менеджер сказал, что раньше требовали справку о доходах, но теперь достаточно анкеты и подтверждения адреса. \
Комиссия за ведение счёта небольшая, карту выдают через неделю, а интернет-банк подключают сразу в отделении. \
Если паспорт иностранный, нужен перевод и апостиль, иначе документы не примут, поэтому заранее подготовьте бумаги и запишитесь на приём";

fn near_variant() -> String {
    let original = keys_for(Some(BASE)).simhash.unwrap();
    for attempt in 0..1000 {
        let candidate = format!("{BASE} слово{attempt}");
        let keys = keys_for(Some(&candidate));
        if let Some(fingerprint) = keys.simhash
            && (1..=3).contains(&simhash::hamming(original, fingerprint))
            && keys.text_hash != keys_for(Some(BASE)).text_hash
        {
            return candidate;
        }
    }
    panic!("no near variant of the base text was found");
}

async fn assign(pool: &PgPool, message: &NewMessage) {
    let row = support::fetch(pool, message).await;
    let mut tx = pool.begin().await.unwrap();
    threads::assign(&mut tx, &row).await.unwrap();
    tx.commit().await.unwrap();
}

async fn thread_of(pool: &PgPool, chat_id: i64, msg_id: i64) -> Option<i64> {
    sqlx::query_scalar("SELECT thread_id FROM messages WHERE chat_id = $1 AND msg_id = $2")
        .bind(chat_id)
        .bind(msg_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_exact_cluster_exists_only_from_the_second_copy_and_a_redelivery_changes_nothing() {
    let db = database().await;
    let dups = DupIndex::new(db.pool.clone());
    add_chat(&db.pool, 1, None, false).await;
    add_chat(&db.pool, 2, None, false).await;
    let first = NewMessage::new(1, 10, "2026-12-01T10:00:00Z").text(BASE);
    let second = NewMessage::new(2, 20, "2026-12-02T10:00:00Z")
        .text(BASE)
        .sender(2);

    dups.sync(&add_message(&db.pool, &first).await)
        .await
        .unwrap();
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM dup_clusters").await,
        0
    );

    let row = add_message(&db.pool, &second).await;
    dups.sync(&row).await.unwrap();
    dups.sync(&row).await.unwrap();
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM dup_clusters").await,
        1
    );
    let (copies, chats): (i32, i32) = sqlx::query_as("SELECT copies, chats FROM dup_clusters")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!((copies, chats), (2, 2));
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM dup_members WHERE exact").await,
        2
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_near_copy_joins_through_the_bands_and_is_not_exact() {
    let db = database().await;
    let dups = DupIndex::new(db.pool.clone());
    add_chat(&db.pool, 1, None, false).await;
    let original = NewMessage::new(1, 10, "2026-12-01T10:00:00Z").text(BASE);
    let repost = NewMessage::new(1, 11, "2026-12-03T10:00:00Z").text(&near_variant());
    dups.sync(&add_message(&db.pool, &original).await)
        .await
        .unwrap();
    dups.sync(&add_message(&db.pool, &repost).await)
        .await
        .unwrap();

    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM dup_clusters").await,
        1
    );
    assert_eq!(
        count(
            &db.pool,
            "SELECT count(*) FROM dup_members WHERE msg_id = 11 AND NOT exact"
        )
        .await,
        1
    );
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM simhash_bands").await,
        8
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_band_row_whose_message_changed_its_fingerprint_is_ignored() {
    let db = database().await;
    let dups = DupIndex::new(db.pool.clone());
    add_chat(&db.pool, 1, None, false).await;
    let original = NewMessage::new(1, 10, "2026-12-01T10:00:00Z").text(BASE);
    dups.sync(&add_message(&db.pool, &original).await)
        .await
        .unwrap();
    sqlx::query("UPDATE messages SET simhash = simhash # 1234567890123 WHERE msg_id = 10")
        .execute(&db.pool)
        .await
        .unwrap();

    let repost = NewMessage::new(1, 11, "2026-12-03T10:00:00Z").text(&near_variant());
    dups.sync(&add_message(&db.pool, &repost).await)
        .await
        .unwrap();
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM dup_clusters").await,
        0
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_edit_that_changes_the_text_leaves_the_cluster_and_a_delete_shrinks_it() {
    let db = database().await;
    let dups = DupIndex::new(db.pool.clone());
    add_chat(&db.pool, 1, None, false).await;
    for (msg, day) in [(10, "01"), (11, "02"), (12, "03")] {
        let message = NewMessage::new(1, msg, &format!("2026-12-{day}T10:00:00Z")).text(BASE);
        dups.sync(&add_message(&db.pool, &message).await)
            .await
            .unwrap();
    }
    assert_eq!(
        count(&db.pool, "SELECT copies::bigint FROM dup_clusters").await,
        3
    );

    sqlx::query("UPDATE messages SET text = 'Продаётся велосипед горный почти новый, использовался один сезон, цена договорная, самовывоз из центра' WHERE msg_id = 12")
        .execute(&db.pool)
        .await
        .unwrap();
    let edited = support::fetch(&db.pool, &NewMessage::new(1, 12, "2026-12-03T10:00:00Z")).await;
    dups.sync(&edited).await.unwrap();
    assert_eq!(
        count(&db.pool, "SELECT copies::bigint FROM dup_clusters").await,
        2
    );

    dups.remove(1, &[11]).await.unwrap();
    assert_eq!(
        count(&db.pool, "SELECT copies::bigint FROM dup_clusters").await,
        1
    );
    dups.remove(1, &[10]).await.unwrap();
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM dup_clusters").await,
        0
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_reply_chain_is_one_discussion_with_its_counts() {
    let db = database().await;
    let messages = [
        NewMessage::new(1, 1, "2026-12-01T10:00:00Z")
            .text("вопрос про счёт")
            .sender(1),
        NewMessage::new(1, 2, "2026-12-01T10:30:00Z")
            .text("ответ")
            .sender(2)
            .reply_to(1),
        NewMessage::new(1, 3, "2026-12-01T11:00:00Z")
            .text("уточнение")
            .sender(1)
            .reply_to(2),
    ];
    for message in &messages {
        add_message(&db.pool, message).await;
        assign(&db.pool, message).await;
        assign(&db.pool, message).await;
    }
    for id in 1..=3 {
        assert_eq!(thread_of(&db.pool, 1, id).await, Some(1));
    }
    let (count, authors, replies): (i32, i32, i32) = sqlx::query_as(
        "SELECT msg_count, authors, replies FROM threads WHERE chat_id = 1 AND thread_id = 1",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!((count, authors, replies), (3, 2, 2));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_forum_topic_is_one_discussion_and_a_quick_second_post_of_the_sender_joins() {
    let db = database().await;
    let messages = [
        NewMessage::new(1, 10, "2026-12-01T10:00:00Z")
            .text("тема форума")
            .sender(1)
            .topic(5),
        NewMessage::new(1, 20, "2026-12-01T15:00:00Z")
            .text("позже в той же теме")
            .sender(2)
            .topic(5),
        NewMessage::new(1, 30, "2026-12-02T10:00:00Z")
            .text("первое")
            .sender(3),
        NewMessage::new(1, 31, "2026-12-02T10:02:00Z")
            .text("второе")
            .sender(3),
        NewMessage::new(1, 32, "2026-12-02T10:05:30Z")
            .text("через пять минут")
            .sender(3),
    ];
    for message in &messages {
        add_message(&db.pool, message).await;
        assign(&db.pool, message).await;
    }
    assert_eq!(thread_of(&db.pool, 1, 20).await, Some(10));
    assert_eq!(thread_of(&db.pool, 1, 31).await, Some(30));
    assert_eq!(thread_of(&db.pool, 1, 32).await, Some(32));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_parent_that_arrives_late_merges_the_discussion_of_its_reply() {
    let db = database().await;
    let reply = NewMessage::new(1, 51, "2026-12-01T10:05:00Z")
        .text("ответ раньше вопроса")
        .sender(2)
        .reply_to(50);
    add_message(&db.pool, &reply).await;
    assign(&db.pool, &reply).await;
    assert_eq!(thread_of(&db.pool, 1, 51).await, Some(51));

    let parent = NewMessage::new(1, 50, "2026-12-01T10:00:00Z")
        .text("вопрос")
        .sender(1);
    add_message(&db.pool, &parent).await;
    assign(&db.pool, &parent).await;

    assert_eq!(thread_of(&db.pool, 1, 51).await, Some(50));
    assert_eq!(
        count(
            &db.pool,
            "SELECT count(*) FROM threads WHERE thread_id = 51"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &db.pool,
            "SELECT msg_count::bigint FROM threads WHERE thread_id = 50"
        )
        .await,
        2
    );
    assert_eq!(
        count(
            &db.pool,
            "SELECT count(*) FROM thread_members WHERE thread_id = 50"
        )
        .await,
        2
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_service_message_stands_alone_and_a_deleted_one_leaves_the_counts() {
    let db = database().await;
    let service = NewMessage::new(1, 1, "2026-12-01T10:00:00Z").service();
    add_message(&db.pool, &service).await;
    assign(&db.pool, &service).await;
    assert_eq!(thread_of(&db.pool, 1, 1).await, Some(1));
    assert_eq!(count(&db.pool, "SELECT count(*) FROM threads").await, 0);

    let (first, second) = (
        NewMessage::new(1, 2, "2026-12-01T11:00:00Z")
            .text("раз")
            .sender(1),
        NewMessage::new(1, 3, "2026-12-01T11:01:00Z")
            .text("два")
            .sender(1),
    );
    for message in [&first, &second] {
        add_message(&db.pool, message).await;
        assign(&db.pool, message).await;
    }
    assert_eq!(
        count(&db.pool, "SELECT msg_count::bigint FROM threads").await,
        2
    );
    sqlx::query("UPDATE messages SET deleted_at = now() WHERE msg_id = 3")
        .execute(&db.pool)
        .await
        .unwrap();
    let mut tx = db.pool.begin().await.unwrap();
    threads::remove(&mut tx, 1, &[3]).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        count(&db.pool, "SELECT msg_count::bigint FROM threads").await,
        1
    );
    assert_eq!(thread_of(&db.pool, 1, 3).await, Some(2));
}
