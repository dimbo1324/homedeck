use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use homedeck_chats::archive_settings::{self, ArchiveSettings};
use homedeck_chats::{UtcSeconds, demo};
use homedeck_knowledge::period::PeriodContext;

use super::*;
use crate::dto::KnowledgeIndexState;

const PATIENCE: Duration = Duration::from_secs(60);
const NOW: UtcSeconds = UtcSeconds(1_796_100_000);

fn places(dir: &Path) -> Places {
    Places {
        settings_dir: dir.join("settings"),
        data_dir: dir.join("data"),
        desktop: Some(dir.join("desktop")),
    }
}

fn demo_places() -> (tempfile::TempDir, Places) {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    let now = UtcSeconds(homedeck_core::time::unix_timestamp_now());
    demo::write_demo_archive(&archive_settings::demo_root(&places.data_dir), now).expect("demo");
    archive_settings::save(
        &places.settings_dir,
        &ArchiveSettings {
            archive_root: None,
            use_demo: true,
        },
    )
    .expect("settings");
    (dir, places)
}

type Seen = Arc<Mutex<Vec<KnowledgeIndexStatus>>>;

fn collector() -> (Seen, EmitIndex) {
    let seen: Seen = Arc::default();
    let sink = Arc::clone(&seen);
    (
        seen,
        Arc::new(move |status| sink.lock().expect("events").push(status)),
    )
}

fn host() -> KnowledgeHost {
    KnowledgeHost::with_interval(Duration::from_millis(40))
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < until, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn ready(host: &KnowledgeHost) {
    wait_for("the index to be ready", || {
        host.status().state == KnowledgeIndexState::Ready
    });
}

fn find(places: &Places, host: &KnowledgeHost, emit: &EmitIndex, query: &str) -> KnowledgePage {
    find_with(places, host, emit, query, &KnowledgeFilters::default())
}

fn find_with(
    places: &Places,
    host: &KnowledgeHost,
    emit: &EmitIndex,
    query: &str,
    filters: &KnowledgeFilters,
) -> KnowledgePage {
    let args = check_search(query, filters, KnowledgeSort::Newest, 50, 0).expect("arguments");
    search(places, host, Arc::clone(emit), &args).expect("search")
}

#[test]
fn the_indexer_emits_index_events_in_order_and_goes_quiet_when_done() {
    let (_dir, places) = demo_places();
    let (seen, emit) = collector();
    let host = host();
    status(&places, &host, emit).expect("status");
    ready(&host);
    std::thread::sleep(Duration::from_millis(300));
    let events = seen.lock().expect("events").clone();
    assert!(!events.is_empty());
    assert_eq!(
        events.last().map(|event| event.state),
        Some(KnowledgeIndexState::Ready)
    );
    let indexed: Vec<u64> = events.iter().map(|event| event.indexed).collect();
    assert!(
        indexed.windows(2).all(|pair| pair[0] <= pair[1]),
        "{indexed:?}"
    );
    let last = events.last().expect("last");
    assert_eq!(last.indexed, last.total);
    assert!(last.indexed > 300);
    let count = events.len();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        seen.lock().expect("events").len(),
        count,
        "an idle pass says nothing"
    );
    host.stop(Duration::from_secs(5));
}

#[test]
fn the_demo_is_searchable_and_the_filters_narrow_it() {
    let (_dir, places) = demo_places();
    let (_seen, emit) = collector();
    let host = host();
    status(&places, &host, Arc::clone(&emit)).expect("status");
    ready(&host);

    let trail = find(&places, &host, &emit, "trail");
    assert!(
        trail.total > 0
            && trail
                .hits
                .iter()
                .all(|hit| hit.text.to_lowercase().contains("trail"))
    );
    assert!(
        trail.hits.iter().all(|hit| hit.link.is_none()),
        "the demo has no Telegram links"
    );
    assert_eq!(trail.index.state, KnowledgeIndexState::Ready);

    let links = find_with(
        &places,
        &host,
        &emit,
        "",
        &KnowledgeFilters {
            links: true,
            ..Default::default()
        },
    );
    assert!(
        links.total > 0
            && links
                .hits
                .iter()
                .all(|hit| hit.text.contains("https://example.org/"))
    );
    let replies = find_with(
        &places,
        &host,
        &emit,
        "",
        &KnowledgeFilters {
            replies: true,
            ..Default::default()
        },
    );
    assert!(replies.total > 0 && replies.hits.iter().all(|hit| hit.reply_to.is_some()));
    let media = find_with(
        &places,
        &host,
        &emit,
        "",
        &KnowledgeFilters {
            media: true,
            ..Default::default()
        },
    );
    assert!(media.total > 0 && media.hits.iter().all(|hit| hit.media_type.is_some()));
    let deleted = find_with(
        &places,
        &host,
        &emit,
        "",
        &KnowledgeFilters {
            deleted: true,
            ..Default::default()
        },
    );
    assert!(deleted.total >= 2 && deleted.hits.iter().all(|hit| hit.deleted));

    let week = find_with(
        &places,
        &host,
        &emit,
        "",
        &KnowledgeFilters {
            period: Some("last week".into()),
            ..Default::default()
        },
    );
    assert!(week.total > 0, "last week finds something in the demo");
    assert!(!week.periods.is_empty());

    let one_chat = find_with(
        &places,
        &host,
        &emit,
        "",
        &KnowledgeFilters {
            chat: Some("-1001999000002".into()),
            ..Default::default()
        },
    );
    assert!(
        one_chat
            .hits
            .iter()
            .all(|hit| hit.chat_id == -1_001_999_000_002)
    );
    assert!(one_chat.total > 0);
    host.stop(Duration::from_secs(5));
}

#[test]
fn a_message_comes_with_its_neighbours_and_a_real_archive_keeps_its_links() {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    let root = dir.path().join("chosen");
    demo::write_demo_archive(&root, UtcSeconds(homedeck_core::time::unix_timestamp_now()))
        .expect("archive");
    archive_settings::save(
        &places.settings_dir,
        &ArchiveSettings {
            archive_root: Some(root),
            use_demo: false,
        },
    )
    .expect("settings");
    let (_seen, emit) = collector();
    let host = host();
    status(&places, &host, Arc::clone(&emit)).expect("status");
    ready(&host);
    let page = find(&places, &host, &emit, "trail");
    let hit = &page.hits[0];
    assert!(
        hit.link
            .as_deref()
            .is_some_and(|link| link.starts_with("https://t.me/c/"))
    );
    let around = context(
        &places,
        &host,
        Arc::clone(&emit),
        hit.chat_id,
        hit.msg_id,
        2,
        2,
    )
    .expect("context");
    assert_eq!(around.chat_id, hit.chat_id);
    assert_eq!(
        around
            .messages
            .iter()
            .filter(|message| message.is_target)
            .count(),
        1
    );
    assert!(around.messages.len() >= 3);
    assert!(
        around
            .messages
            .windows(2)
            .all(|pair| pair[0].msg_id < pair[1].msg_id)
    );
    let missing = context(&places, &host, emit, hit.chat_id, 1, 2, 2).expect_err("no such message");
    assert_eq!(missing.code, Some("not_found"));
    host.stop(Duration::from_secs(5));
}

#[test]
fn a_rebuild_goes_through_building_and_ends_ready_with_the_same_messages() {
    let (_dir, places) = demo_places();
    let (seen, emit) = collector();
    let host = host();
    status(&places, &host, Arc::clone(&emit)).expect("status");
    ready(&host);
    let before = host.status().indexed;
    seen.lock().expect("events").clear();
    rebuild(&places, &host, Arc::clone(&emit)).expect("rebuild");
    wait_for("the rebuild to end", || {
        let events = seen.lock().expect("events");
        events
            .iter()
            .any(|event| event.state == KnowledgeIndexState::Building)
            && events
                .last()
                .is_some_and(|event| event.state == KnowledgeIndexState::Ready)
    });
    assert_eq!(host.status().indexed, before);
    host.stop(Duration::from_secs(5));
}

#[test]
fn a_missing_archive_starts_nothing_and_a_search_says_the_index_is_unavailable() {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    let (_seen, emit) = collector();
    let host = host();
    archive_settings::save(
        &places.settings_dir,
        &ArchiveSettings {
            archive_root: Some(dir.path().join("nowhere")),
            use_demo: false,
        },
    )
    .expect("settings");
    assert_eq!(
        status(&places, &host, Arc::clone(&emit))
            .expect("status")
            .state,
        KnowledgeIndexState::Idle
    );
    assert!(!host.is_running());
    assert!(
        !dir.path().join("nowhere").exists(),
        "looking creates nothing"
    );
    let args = check_search(
        "bank",
        &KnowledgeFilters::default(),
        KnowledgeSort::Newest,
        10,
        0,
    )
    .expect("arguments");
    let error = search(&places, &host, Arc::clone(&emit), &args).expect_err("no index");
    assert_eq!(error.code, Some("index_unavailable"));
    let error = rebuild(&places, &host, emit).expect_err("nothing to rebuild");
    assert_eq!(error.code, Some("index_unavailable"));
}

#[test]
fn quitting_stops_the_indexer_within_the_grace_period() {
    let (_dir, places) = demo_places();
    let (_seen, emit) = collector();
    let host = KnowledgeHost::default();
    status(&places, &host, emit).expect("status");
    assert!(host.is_running());
    let started = Instant::now();
    assert!(host.stop(Duration::from_secs(5)));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(!host.is_running());
    assert!(
        host.stop(Duration::from_secs(5)),
        "stopping twice is harmless"
    );
}

#[test]
fn a_bad_query_names_its_position_and_a_composed_query_is_what_the_index_reads() {
    let error = check_search(
        "a \"bank",
        &KnowledgeFilters::default(),
        KnowledgeSort::Newest,
        10,
        0,
    )
    .expect_err("unbalanced");
    assert_eq!(error.code, Some("query_invalid"));
    assert!(error.message.contains("(character 3)"), "{}", error.message);
    let filters = KnowledgeFilters {
        links: true,
        deleted: true,
        ..Default::default()
    };
    assert_eq!(
        composed_query("  bank ", &filters),
        "bank has:link is:deleted"
    );
    assert_eq!(composed_query("", &filters), "has:link is:deleted");
}

#[test]
fn periods_are_resolved_in_the_zone_given_and_unknown_ones_refused() {
    let zone = PeriodContext::in_zone(NOW, "UTC").expect("zone");
    let week = resolve_period("7d", &zone).expect("week");
    assert_eq!(week.until - week.since, 7 * 86_400);
    assert_eq!(week.time_zone, "UTC");
    assert_eq!(week.until, NOW.0);
    let refused = resolve_period("sometime soon", &zone).expect_err("unknown");
    assert_eq!(refused.code, Some("period_unrecognized"));
}
