//! Table tests of the pure parts: marked ids, links, the mapper, the settings file.

use homedeck_chats::UtcSeconds;
use homedeck_core::AppPaths;

use crate::gateway::mapper::{
    MapOptions, MediaKind, MediaView, MessageView, map_message, service_kind,
};
use crate::ids::{PeerKind, message_link, split_marked};
use crate::settings::{self, TelegramSettings};

#[test]
fn marked_ids_match_telethon_for_user_group_and_channel() {
    use crate::ids::marked_id;
    let table = [
        (PeerKind::User, 777_000, 777_000),
        (PeerKind::Group, 12_345, -12_345),
        (PeerKind::Channel, 1_234_567_890, -1_001_234_567_890),
        (PeerKind::Channel, 1, -1_000_000_000_001),
        (PeerKind::Group, 1, -1),
    ];
    for (kind, bare, marked) in table {
        assert_eq!(marked_id(kind, bare), marked, "{kind:?} {bare}");
        assert_eq!(split_marked(marked), (kind, bare), "{marked}");
    }
}

#[test]
fn message_links_match_chatimport() {
    assert_eq!(
        message_link(-1_001_234_567_890, Some("example_group"), 4821).as_deref(),
        Some("https://t.me/example_group/4821")
    );
    assert_eq!(
        message_link(-1_001_234_567_890, None, 4821).as_deref(),
        Some("https://t.me/c/1234567890/4821")
    );
    assert_eq!(
        message_link(-1_001_234_567_890, Some(""), 7).as_deref(),
        Some("https://t.me/c/1234567890/7")
    );
    assert_eq!(
        message_link(-12_345, None, 7),
        None,
        "a basic group has no address"
    );
    assert_eq!(message_link(777_000, None, 7), None);
}

fn options(names: bool) -> MapOptions<'static> {
    MapOptions {
        fetched_at: UtcSeconds(1_800_000_100),
        include_sender_names: names,
        chat_username: None,
    }
}

fn view() -> MessageView {
    MessageView {
        chat_id: -1_001_234_567_890,
        id: 4821,
        date: 1_800_000_000,
        text: "Does any bank open an account without residency?".to_string(),
        sender_id: Some(555_000_111),
        sender_name: Some("Ana Perez".to_string()),
        sender_username: Some("ana_p".to_string()),
        ..MessageView::default()
    }
}

#[test]
fn the_mapper_carries_the_wire_fields_into_the_record() {
    let record = map_message(&view(), &options(true));
    assert_eq!((record.chat_id, record.msg_id), (-1_001_234_567_890, 4821));
    assert_eq!(
        (record.date, record.fetched_at),
        (UtcSeconds(1_800_000_000), UtcSeconds(1_800_000_100))
    );
    assert_eq!(record.sender_name.as_deref(), Some("Ana Perez"));
    assert_eq!(record.sender_username.as_deref(), Some("ana_p"));
    assert_eq!(
        record.link.as_deref(),
        Some("https://t.me/c/1234567890/4821")
    );
    assert!(record.edit_date.is_none() && record.media.is_none() && record.service.is_none());
}

#[test]
fn sender_names_are_left_out_when_the_setting_is_off() {
    let record = map_message(&view(), &options(false));
    assert_eq!(record.sender_id, Some(555_000_111), "the id stays");
    assert!(record.sender_name.is_none() && record.sender_username.is_none());
}

#[test]
fn replies_and_forum_topics_follow_the_chatimport_rules() {
    let mut reply = view();
    reply.reply_to_msg_id = Some(4810);
    let plain = map_message(&reply, &options(true));
    assert_eq!((plain.reply_to_msg_id, plain.topic_id), (Some(4810), None));

    let mut in_topic = reply.clone();
    in_topic.forum_topic = true;
    in_topic.reply_to_top_id = Some(4700);
    let record = map_message(&in_topic, &options(true));
    assert_eq!(
        (record.reply_to_msg_id, record.topic_id),
        (Some(4810), Some(4700))
    );

    let mut topic_starter = view();
    topic_starter.forum_topic = true;
    topic_starter.reply_to_msg_id = Some(4700);
    let record = map_message(&topic_starter, &options(true));
    assert_eq!(
        (record.reply_to_msg_id, record.topic_id),
        (None, Some(4700)),
        "a reply to the topic itself is no reply"
    );
}

#[test]
fn service_actions_map_to_the_archives_words() {
    let table = [
        ("ChatAddUser", "join"),
        ("ChatJoinedByLink", "join"),
        ("ChatDeleteUser", "leave"),
        ("PinMessage", "pin"),
        ("ChatEditTitle", "title_change"),
        ("TopicCreate", "topic_create"),
        ("GroupCallScheduled", "call"),
        ("SomethingNew", "other"),
    ];
    for (action, word) in table {
        assert_eq!(service_kind(action), word, "{action}");
    }
    let mut joined = view();
    joined.service_action = Some("ChatAddUser".to_string());
    joined.media = Some(MediaView {
        kind: Some(MediaKind::Photo),
        ..MediaView::default()
    });
    let record = map_message(&joined, &options(true));
    assert_eq!(record.service.as_deref(), Some("join"));
    assert!(record.media.is_none(), "a service message carries no media");
}

#[test]
fn media_is_described_by_kind_and_size() {
    for (kind, word) in [
        (MediaKind::Photo, "photo"),
        (MediaKind::Sticker, "sticker"),
        (MediaKind::Voice, "voice"),
        (MediaKind::VideoNote, "video_note"),
        (MediaKind::Video, "video"),
        (MediaKind::Audio, "audio"),
        (MediaKind::Document, "document"),
    ] {
        let mut with_media = view();
        with_media.media = Some(MediaView {
            kind: Some(kind),
            mime: Some("x/y".to_string()),
            size: Some(1234),
            duration: Some(12.9),
            width: Some(640),
            height: Some(480),
            file_name: Some("name.bin".to_string()),
        });
        let media = map_message(&with_media, &options(true))
            .media
            .expect("media");
        assert_eq!(media.kind, word);
        assert_eq!(
            (media.size, media.duration, media.width, media.height),
            (Some(1234), Some(12), Some(640), Some(480))
        );
        assert!(
            media.file.is_none(),
            "`file` is filled in only when a download is saved"
        );
    }
    let mut web_page = view();
    web_page.media = Some(MediaView::default());
    assert!(
        map_message(&web_page, &options(true)).media.is_none(),
        "a link preview is not media"
    );
}

#[test]
fn a_public_chat_links_by_its_name_and_edits_carry_their_date() {
    let mut edited = view();
    edited.edit_date = Some(1_800_000_050);
    let options = MapOptions {
        chat_username: Some("example_group"),
        ..options(true)
    };
    let record = map_message(&edited, &options);
    assert_eq!(
        record.link.as_deref(),
        Some("https://t.me/example_group/4821")
    );
    assert_eq!(record.edit_date, Some(UtcSeconds(1_800_000_050)));
}

#[test]
fn the_defaults_are_those_of_chatimports_example_config() {
    let defaults = TelegramSettings::default();
    assert_eq!(
        (
            defaults.telegram.api_id,
            defaults.telegram.flood_sleep_threshold
        ),
        (0, 120)
    );
    assert!(defaults.output.include_sender_names);
    assert_eq!(defaults.output.max_chunk_mb, 20);
    assert_eq!(defaults.library.reload_check_seconds, 10);
    assert_eq!(
        (
            defaults.recheck.enabled,
            defaults.recheck.days,
            defaults.recheck.daily_at.as_str()
        ),
        (true, 7, "04:00")
    );
    assert_eq!(
        (
            defaults.live.flush_every_messages,
            defaults.live.flush_every_seconds,
            defaults.live.reconcile_every_minutes
        ),
        (5, 30, 10)
    );
    assert_eq!(
        (
            defaults.backfill.batch_size,
            defaults.backfill.max_parallel_chats
        ),
        (100, 1)
    );
    assert_eq!(
        (
            defaults.backfill.pause_between_requests_sec,
            defaults.backfill.pause_between_chats_sec
        ),
        (1.0, 5.0)
    );
    assert_eq!(
        (
            defaults.disk.low_watermark_gb,
            defaults.disk.high_watermark_gb
        ),
        (15, 17)
    );
    assert_eq!(
        (
            defaults.disk.check_every_minutes,
            defaults.disk.protect_recent_days
        ),
        (5, 30)
    );
    assert_eq!(
        (
            defaults.watch.check_every_seconds,
            defaults.watch.confirm_checks
        ),
        (10, 2)
    );
    assert!(!defaults.media.enabled && defaults.media.types.is_empty());
    assert_eq!(defaults.media.max_file_mb, 50);
    assert!(defaults.events.track_edits && defaults.events.track_deletes);
    assert!(
        !defaults.collector.enabled,
        "collection is off until it is switched on"
    );
    defaults.validate().expect("the defaults are valid");
}

#[test]
fn invalid_settings_are_refused_with_the_field_named() {
    type Change = Box<dyn Fn(&mut TelegramSettings)>;
    let mut cases: Vec<(&str, Change)> = vec![
        ("max_chunk_mb", Box::new(|s| s.output.max_chunk_mb = 0)),
        ("recheck.days", Box::new(|s| s.recheck.days = 0)),
        (
            "daily_at",
            Box::new(|s| s.recheck.daily_at = "4am".to_string()),
        ),
        (
            "time zone",
            Box::new(|s| s.recheck.timezone = "Mars/Olympus".to_string()),
        ),
        ("live", Box::new(|s| s.live.flush_every_messages = 0)),
        ("batch_size", Box::new(|s| s.backfill.batch_size = 0)),
        (
            "pauses",
            Box::new(|s| s.backfill.pause_between_requests_sec = -1.0),
        ),
        (
            "high_watermark_gb",
            Box::new(|s| s.disk.high_watermark_gb = 15),
        ),
        (
            "media.types",
            Box::new(|s| s.media.types = vec!["executable".to_string()]),
        ),
    ];
    for (name, change) in cases.drain(..) {
        let mut settings = TelegramSettings::default();
        change(&mut settings);
        let error = settings.validate().expect_err(name).to_string();
        assert!(
            error.contains(name.split('.').next_back().expect("a name")) || error.contains("must"),
            "{name}: {error}"
        );
    }
}

fn paths() -> (tempfile::TempDir, AppPaths) {
    let dir = tempfile::tempdir().expect("a folder");
    let paths = AppPaths::for_root(dir.path());
    (dir, paths)
}

#[test]
fn saving_keeps_the_keys_other_modules_keep_in_the_same_file() {
    let (_dir, paths) = paths();
    let file = settings::settings_file(&paths);
    std::fs::create_dir_all(file.parent().expect("a folder")).expect("created");
    std::fs::write(
        &file,
        r#"{"use_demo": true, "output": {"archive_root": "D:/Chats", "max_chunk_mb": 5}, "future": {"a": 1}}"#,
    )
    .expect("written");
    assert_eq!(settings::load(&paths).output.max_chunk_mb, 5);

    let mut changed = settings::load(&paths);
    changed.collector.enabled = true;
    changed.media.max_file_mb = 10;
    settings::save(&paths, &changed).expect("saved");

    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("read")).expect("json");
    assert_eq!(saved["use_demo"], true);
    assert_eq!(saved["output"]["archive_root"], "D:/Chats");
    assert_eq!(saved["future"]["a"], 1);
    assert_eq!(saved["collector"]["enabled"], true);
    assert_eq!(saved["media"]["max_file_mb"], 10);
    assert_eq!(settings::load(&paths), changed);
}

#[test]
fn a_file_that_does_not_parse_is_never_overwritten() {
    let (_dir, paths) = paths();
    let file = settings::settings_file(&paths);
    std::fs::create_dir_all(file.parent().expect("a folder")).expect("created");
    std::fs::write(&file, "{ broken").expect("written");
    assert_eq!(settings::load(&paths), TelegramSettings::default());
    let error = settings::save(&paths, &TelegramSettings::default()).expect_err("refused");
    assert_eq!(error.code(), "settings_damaged");
    assert_eq!(std::fs::read_to_string(&file).expect("read"), "{ broken");
}

#[test]
fn a_missing_file_gives_the_defaults_and_saving_creates_it() {
    let (_dir, paths) = paths();
    assert_eq!(settings::load(&paths), TelegramSettings::default());
    settings::save(&paths, &TelegramSettings::default()).expect("saved");
    assert!(settings::settings_file(&paths).is_file());
}
