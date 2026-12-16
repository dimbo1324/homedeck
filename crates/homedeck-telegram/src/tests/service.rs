//! The facade over a real thread. The service thread keeps real time here, so the settings
//! turn the pauses to zero; the scripted gateway is built inside the thread and is fed live
//! events through a channel the test holds.

use std::sync::Arc;
use std::time::{Duration, Instant};

use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::{MessageRecord, Record};
use tokio::sync::mpsc;

use super::fakes::*;
use crate::clock::SharedClock;
use crate::env::Limits;
use crate::error::TelegramError;
use crate::events::{LoginStep, ServiceEvent};
use crate::gateway::{ChatEvent, DialogInfo, DialogKind};
use crate::io::IoMode;
use crate::service::{
    CommandReply, ForeignWriterProbe, ServiceCommand, ServiceConfig, TelegramService, Wiring,
};
use crate::settings::TelegramSettings;
use crate::status::RunState;

struct Quiet;

impl ForeignWriterProbe for Quiet {
    fn chatimport_running(&self) -> bool {
        false
    }
}

struct Busy;

impl ForeignWriterProbe for Busy {
    fn chatimport_running(&self) -> bool {
        true
    }
}

struct Running {
    service: TelegramService,
    dir: tempfile::TempDir,
    events: crossbeam_channel::Receiver<ServiceEvent>,
    feed: mpsc::UnboundedSender<ChatEvent>,
}

fn settings() -> TelegramSettings {
    let mut settings = TelegramSettings::default();
    settings.collector.enabled = true;
    settings.telegram.api_id = 12345;
    settings.backfill.pause_between_requests_sec = 0.0;
    settings.backfill.pause_between_chats_sec = 0.0;
    settings.recheck.pause_between_chats_sec = 0.0;
    settings
}

fn config(
    dir: &tempfile::TempDir,
    settings: TelegramSettings,
    probe: Arc<dyn ForeignWriterProbe>,
) -> ServiceConfig {
    std::fs::write(
        dir.path().join("chats.toml"),
        "[[chat]]\nref = \"-1001234567890\"\nname = \"Alpha\"\n",
    )
    .expect("a library");
    ServiceConfig {
        archive_root: dir.path().join("archive"),
        library_path: dir.path().join("chats.toml"),
        session_path: dir.path().join("session.sqlite"),
        settings,
        api_hash: None,
        probe,
    }
}

fn start(
    settings: TelegramSettings,
    probe: Arc<dyn ForeignWriterProbe>,
    prepare: impl FnOnce(&ScriptedGateway) + Send + 'static,
) -> Result<Running, TelegramError> {
    start_with_io(IoMode::Inline, settings, probe, prepare)
}

fn start_with_io(
    io: IoMode,
    settings: TelegramSettings,
    probe: Arc<dyn ForeignWriterProbe>,
    prepare: impl FnOnce(&ScriptedGateway) + Send + 'static,
) -> Result<Running, TelegramError> {
    let dir = tempfile::tempdir().expect("a folder");
    let (events_sender, events) = crossbeam_channel::unbounded();
    let (feed, receiver) = mpsc::unbounded_channel();
    let wiring = Wiring {
        limits: Limits::default(),
        io,
        clock: SharedClock::system(),
    };
    let service = TelegramService::start_with(
        config(&dir, settings, probe),
        events_sender,
        wiring,
        move |_clock| {
            let gateway = ScriptedGateway::with_events(receiver);
            gateway.set_dialogs(vec![DialogInfo::new(CHAT, "Alpha", DialogKind::Supergroup)]);
            gateway.set_messages(CHAT, run_of(CHAT, 1, 12, t0()));
            prepare(&gateway);
            Ok(gateway)
        },
    )?;
    Ok(Running {
        service,
        dir,
        events,
        feed,
    })
}

fn wait_for(mut condition: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(20) {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    condition()
}

fn alpha_folder(running: &Running) -> std::path::PathBuf {
    running
        .dir
        .path()
        .join("archive")
        .join("alpha_-1001234567890")
}

fn live(running: &Running) -> bool {
    running
        .service
        .status()
        .chats
        .first()
        .is_some_and(|chat| chat.phase == "live")
}

#[test]
fn collection_is_off_by_default() {
    let off = TelegramSettings::default();
    let error = start(off, Arc::new(Quiet), |_| {}).err().expect("refused");
    assert!(matches!(error, TelegramError::Disabled), "{error}");
}

#[test]
fn a_service_without_an_api_id_does_not_start() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut without = settings();
    without.telegram.api_id = 0;
    let (sender, _events) = crossbeam_channel::unbounded();
    let error = TelegramService::start(config(&dir, without, Arc::new(Quiet)), sender)
        .err()
        .expect("refused");
    assert!(matches!(error, TelegramError::NotConfigured), "{error}");
    assert!(!dir.path().join("archive").exists(), "nothing was touched");
}

#[test]
fn a_running_chatimport_prevents_the_collector_from_starting() {
    let dir = tempfile::tempdir().expect("a folder");
    let (sender, _events) = crossbeam_channel::unbounded();
    let wiring = Wiring {
        limits: Limits::default(),
        io: IoMode::Inline,
        clock: SharedClock::system(),
    };
    let error = TelegramService::start_with(
        config(&dir, settings(), Arc::new(Busy)),
        sender,
        wiring,
        |_clock| Ok(ScriptedGateway::new_owned()),
    )
    .err()
    .expect("refused");
    assert!(matches!(error, TelegramError::ChatImportRunning), "{error}");
    ArchiveLock::acquire(&dir.path().join("archive")).expect("the lock was never taken");
    assert!(
        crate::service::is_chatimport_name("ChatImport.exe")
            && crate::service::is_chatimport_name("chatimport")
    );
    assert!(
        !crate::service::is_chatimport_name("chatimport-viewer")
            && !crate::service::is_chatimport_name("python")
    );
}

#[test]
fn the_archive_lock_is_released_on_stop() {
    let running = start(settings(), Arc::new(Quiet), |_| {}).expect("started");
    let root = running.dir.path().join("archive");
    assert!(matches!(
        ArchiveLock::acquire(&root),
        Err(homedeck_chats::ChatsError::Locked { .. })
    ));
    let second = {
        let (sender, _events) = crossbeam_channel::unbounded();
        let wiring = Wiring {
            limits: Limits::default(),
            io: IoMode::Inline,
            clock: SharedClock::system(),
        };
        let mut other = config(&running.dir, settings(), Arc::new(Quiet));
        other.archive_root = root.clone();
        TelegramService::start_with(other, sender, wiring, |_clock| {
            Ok(ScriptedGateway::new_owned())
        })
        .err()
    };
    assert!(
        matches!(second, Some(TelegramError::ArchiveBusy)),
        "{second:?}"
    );

    running.service.stop(Duration::from_secs(5));
    ArchiveLock::acquire(&root).expect("the lock was released");
}

#[test]
fn the_service_collects_a_library_chat_and_reports_it() {
    let running = start(settings(), Arc::new(Quiet), |_| {}).expect("started");
    assert!(
        wait_for(|| live(&running)),
        "{:?}",
        running.service.status()
    );
    let status = running.service.status();
    assert_eq!(status.state, RunState::Running);
    assert_eq!(status.chats[0].last_id, 12);
    assert_eq!(status.chats[0].records, 12);
    assert_eq!(
        message_ids(&alpha_folder(&running)),
        (1..=12).collect::<Vec<_>>()
    );
    running.service.stop(Duration::from_secs(5));
}

#[test]
fn the_blocking_pool_does_the_file_work_in_production() {
    let running =
        start_with_io(IoMode::Pool, settings(), Arc::new(Quiet), |_| {}).expect("started");
    assert!(
        wait_for(|| live(&running)),
        "{:?}",
        running.service.status()
    );
    assert_eq!(
        message_ids(&alpha_folder(&running)),
        (1..=12).collect::<Vec<_>>()
    );
    running.service.stop(Duration::from_secs(5));
}

#[test]
fn live_events_travel_from_the_gateway_to_the_disk() {
    let running = start(settings(), Arc::new(Quiet), |_| {}).expect("started");
    assert!(wait_for(|| live(&running)));
    for id in 13..=17 {
        let record: MessageRecord = message(CHAT, id, t0() + id, &format!("fresh {id}"));
        running.feed.send(ChatEvent::New(record)).expect("sent");
    }
    assert!(
        wait_for(|| message_ids(&alpha_folder(&running)).len() == 17),
        "{:?}",
        message_ids(&alpha_folder(&running))
    );
    running.service.stop(Duration::from_secs(5));
}

#[test]
fn stop_flushes_buffers_within_the_grace_period() {
    let running = start(settings(), Arc::new(Quiet), |_| {}).expect("started");
    assert!(wait_for(|| live(&running)));
    for id in 13..=15 {
        running
            .feed
            .send(ChatEvent::New(message(CHAT, id, t0() + id, "held")))
            .expect("sent");
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        message_ids(&alpha_folder(&running)).len(),
        12,
        "three events wait for the fifth"
    );
    let folder = alpha_folder(&running);
    let started = Instant::now();
    running.service.stop(Duration::from_secs(5));
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the stop took {:?}",
        started.elapsed()
    );
    assert_eq!(message_ids(&folder), (1..=15).collect::<Vec<_>>());
    assert!(
        records_of(&folder)
            .iter()
            .all(|record| matches!(record, Record::Message(_)))
    );
}

#[test]
fn session_revoked_stops_every_worker() {
    let running = start(settings(), Arc::new(Quiet), |gateway| {
        gateway.fail("history_before", 1, Fault::SessionRevoked);
    })
    .expect("started");
    assert!(
        wait_for(|| running.service.status().state == RunState::NeedLogin),
        "{:?}",
        running.service.status()
    );
    assert!(
        running.service.status().chats.is_empty(),
        "no worker is left"
    );
    assert!(running.events.try_iter().any(|event| matches!(
        event,
        ServiceEvent::Login {
            problem: Some("session_revoked"),
            ..
        }
    )));
    running.service.stop(Duration::from_secs(5));
}

#[test]
fn signing_in_through_the_service_starts_collection() {
    let running = start(settings(), Arc::new(Quiet), |gateway| {
        gateway.script_login(false, "12345", None)
    })
    .expect("started");
    assert!(wait_for(
        || running.service.status().state == RunState::NeedLogin
    ));
    let reply = running
        .service
        .command(ServiceCommand::LoginStart {
            phone: "+34600111222".to_string(),
        })
        .expect("a reply");
    assert!(matches!(reply, CommandReply::Login(login) if login.step == LoginStep::NeedCode));
    let wrong = running
        .service
        .command(ServiceCommand::LoginCode {
            code: "00000".to_string(),
        })
        .expect("a reply");
    assert!(
        matches!(wrong, CommandReply::Login(login) if login.step == LoginStep::NeedCode && login.problem == Some("wrong_code"))
    );
    assert!(running.service.status().chats.is_empty());
    let right = running
        .service
        .command(ServiceCommand::LoginCode {
            code: "12345".to_string(),
        })
        .expect("a reply");
    assert!(matches!(right, CommandReply::Login(login) if login.step == LoginStep::Authorized));
    assert!(wait_for(|| live(&running)));
    let dialogs = running
        .service
        .command(ServiceCommand::ListDialogs)
        .expect("dialogs");
    assert!(matches!(dialogs, CommandReply::Dialogs(list) if list.len() == 1));

    running
        .service
        .command(ServiceCommand::Logout)
        .expect("logged out");
    assert_eq!(running.service.status().state, RunState::NeedLogin);
    assert!(running.service.status().chats.is_empty());
    running.service.stop(Duration::from_secs(5));
}

#[test]
fn pause_and_resume_reach_the_chat_and_the_status() {
    let running = start(settings(), Arc::new(Quiet), |_| {}).expect("started");
    assert!(wait_for(|| live(&running)));
    assert_eq!(
        running
            .service
            .command(ServiceCommand::Pause { chat: None })
            .expect("paused"),
        CommandReply::Chats(1)
    );
    assert!(wait_for(
        || running.service.status().state == RunState::Paused
    ));
    assert_eq!(
        running
            .service
            .command(ServiceCommand::Resume { chat: None })
            .expect("resumed"),
        CommandReply::Chats(1)
    );
    assert!(wait_for(
        || running.service.status().state == RunState::Running
    ));
    let missing = running
        .service
        .command(ServiceCommand::Pause { chat: Some(42) });
    assert!(matches!(missing, Err(TelegramError::BadCommand(_))));
    running.service.stop(Duration::from_secs(5));
}

#[test]
fn the_library_is_reloaded_on_command_and_a_disabled_chat_keeps_its_data() {
    let running = start(settings(), Arc::new(Quiet), |gateway| {
        gateway.set_dialogs(vec![
            DialogInfo::new(CHAT, "Alpha", DialogKind::Supergroup),
            DialogInfo::new(CHAT - 1, "Beta", DialogKind::Supergroup),
        ]);
        gateway.set_messages(CHAT - 1, run_of(CHAT - 1, 1, 5, t0()));
    })
    .expect("started");
    assert!(wait_for(|| live(&running)));
    let library = running.dir.path().join("chats.toml");
    std::fs::write(&library, "[[chat]]\nref = \"-1001234567890\"\nname = \"Alpha\"\n\n[[chat]]\nref = \"-1001234567891\"\nname = \"Beta\"\n").expect("edited");
    running
        .service
        .command(ServiceCommand::ReloadLibrary)
        .expect("reloaded");
    assert!(
        wait_for(|| running.service.status().chats.len() == 2),
        "{:?}",
        running.service.status()
    );

    std::fs::write(&library, "[[chat]]\nref = \"-1001234567890\"\nname = \"Alpha\"\nenabled = false\n\n[[chat]]\nref = \"-1001234567891\"\nname = \"Beta\"\n").expect("edited");
    running
        .service
        .command(ServiceCommand::ReloadLibrary)
        .expect("reloaded");
    assert!(wait_for(|| running.service.status().chats.len() == 1));
    assert_eq!(
        message_ids(&alpha_folder(&running)).len(),
        12,
        "the data of a disabled chat stays"
    );
    running.service.stop(Duration::from_secs(5));
}

#[test]
fn a_stop_does_not_wait_for_a_flood_wait_while_the_library_is_resolved() {
    let running = start(settings(), Arc::new(Quiet), |gateway| {
        gateway.fail("list_dialogs", 1, Fault::Flood(3_600));
    })
    .expect("started");
    std::thread::sleep(Duration::from_millis(400));
    let started = Instant::now();
    running.service.stop(Duration::from_secs(5));
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "the stop waited {:?}",
        started.elapsed()
    );
}

#[test]
fn every_library_entry_reports_its_lookup_without_the_invite_hash() {
    let running = start(settings(), Arc::new(Quiet), |_| {}).expect("started");
    assert!(wait_for(|| live(&running)));
    std::fs::write(
        running.dir.path().join("chats.toml"),
        "[[chat]]\nref = \"-1001234567890\"\nname = \"Alpha\"\n\n\
         [[chat]]\nref = \"@nobody_here\"\n\n\
         [[chat]]\nref = \"https://t.me/+SecretHash123456\"\n",
    )
    .expect("edited");
    running
        .service
        .command(ServiceCommand::ReloadLibrary)
        .expect("reloaded");
    assert!(
        wait_for(|| running.service.status().library.len() == 3),
        "{:?}",
        running.service.status().library
    );
    let status = running.service.status();
    assert!(status.library_synced);
    let found = status
        .library
        .iter()
        .find(|entry| entry.chat_id == Some(CHAT))
        .expect("the alpha entry");
    assert_eq!(found.status, "found");
    assert!(
        status
            .library
            .iter()
            .any(|entry| entry.chat_id.is_none() && entry.status != "found")
    );
    for entry in &status.library {
        assert!(!entry.reference.contains("SecretHash123456"), "{entry:?}");
    }
    assert_eq!(
        message_ids(&alpha_folder(&running)).len(),
        12,
        "an entry that is not found changes nothing on disk"
    );
    running.service.stop(Duration::from_secs(5));
}

#[test]
fn a_recheck_is_answered_at_once_and_recorded_in_the_status() {
    let mut slow = settings();
    slow.recheck.pause_between_chats_sec = 60.0;
    let running = start(slow, Arc::new(Quiet), |gateway| {
        gateway.set_dialogs(vec![
            DialogInfo::new(CHAT, "Alpha", DialogKind::Supergroup),
            DialogInfo::new(CHAT - 1, "Beta", DialogKind::Supergroup),
        ]);
        gateway.set_messages(CHAT - 1, run_of(CHAT - 1, 1, 5, t0()));
    })
    .expect("started");
    std::fs::write(
        running.dir.path().join("chats.toml"),
        "[[chat]]\nref = \"-1001234567890\"\nname = \"Alpha\"\n\n[[chat]]\nref = \"-1001234567891\"\nname = \"Beta\"\n",
    )
    .expect("edited");
    running
        .service
        .command(ServiceCommand::ReloadLibrary)
        .expect("reloaded");
    assert!(wait_for(|| {
        let status = running.service.status();
        status.chats.len() == 2 && status.chats.iter().all(|chat| chat.phase == "live")
    }));
    let started = Instant::now();
    let reply = running
        .service
        .command(ServiceCommand::Recheck {
            chat: None,
            days: Some(1),
        })
        .expect("a recheck");
    assert_eq!(reply, CommandReply::Chats(2));
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "the pause between chats must not hold the reply"
    );
    assert!(
        wait_for(|| running
            .service
            .status()
            .chats
            .iter()
            .any(|chat| chat.last_recheck_at.is_some())),
        "{:?}",
        running.service.status()
    );
    running.service.stop(Duration::from_secs(5));
}
