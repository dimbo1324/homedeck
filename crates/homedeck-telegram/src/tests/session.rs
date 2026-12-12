use std::path::Path;

use grammers_client::session::Session;
use grammers_client::session::types::{
    ChannelKind, ChannelState, PeerAuth, PeerId, PeerInfo, UpdateState, UpdatesState,
};

use super::fakes::*;
use crate::error::GatewayError;
use crate::events::LoginStep;
use crate::login::LoginFlow;
use crate::secret::SecretString;
use crate::service::ServiceCommand;
use crate::session::{Restrict, RusqliteSession, SessionStoreError};

fn files_of(path: &Path) -> Vec<bool> {
    ["", "-wal", "-shm"]
        .iter()
        .map(|suffix| {
            let mut name = path.as_os_str().to_os_string();
            name.push(suffix);
            std::path::PathBuf::from(name).exists()
        })
        .collect()
}

#[test]
fn a_session_survives_being_reopened() {
    run(async {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("telegram").join("session.sqlite");
        {
            let session = RusqliteSession::open(&path, None).expect("opened");
            assert_eq!(session.home_dc_id().expect("a dc"), 2);
            session.set_home_dc_id(4).await.expect("saved");
            let mut dc = session.dc_option(4).expect("a dc").expect("known");
            dc.auth_key = Some([7u8; 256]);
            session.set_dc_option(&dc).await.expect("saved");
            session
                .cache_peers(vec![
                    PeerInfo::User {
                        id: 42,
                        auth: Some(PeerAuth::from_hash(99)),
                        bot: Some(false),
                        is_self: Some(true),
                    },
                    PeerInfo::Channel {
                        id: 1_234_567_890,
                        auth: Some(PeerAuth::from_hash(-77)),
                        kind: Some(ChannelKind::Megagroup),
                    },
                ])
                .await
                .expect("saved");
            session
                .set_update_state(UpdateState::All(UpdatesState {
                    pts: 10,
                    qts: 2,
                    date: 1000,
                    seq: 3,
                    channels: vec![ChannelState {
                        id: 1_234_567_890,
                        pts: 55,
                    }],
                }))
                .await
                .expect("saved");
        }
        let session = RusqliteSession::open(&path, None).expect("reopened");
        assert_eq!(session.home_dc_id().expect("a dc"), 4);
        assert_eq!(
            session.dc_option(4).expect("a dc").expect("known").auth_key,
            Some([7u8; 256])
        );
        let channel = PeerId::channel(1_234_567_890).expect("an id");
        assert_eq!(
            session
                .peer_ref(channel)
                .await
                .expect("read")
                .expect("cached")
                .auth
                .hash(),
            -77
        );
        assert_eq!(channel.bot_api_dialog_id(), Some(-1_001_234_567_890));
        let state = session.updates_state().await.expect("read");
        assert_eq!((state.pts, state.qts, state.seq), (10, 2, 3));
        assert_eq!(
            state.channels,
            vec![ChannelState {
                id: 1_234_567_890,
                pts: 55
            }]
        );
    });
}

#[test]
fn logout_deletes_the_database_and_its_two_companions() {
    run(async {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("session.sqlite");
        let session = RusqliteSession::open(&path, None).expect("opened");
        session.set_home_dc_id(3).await.expect("saved");
        assert!(files_of(&path)[0]);
        session.erase().expect("erased");
        assert_eq!(files_of(&path), [false, false, false]);
    });
}

struct Failing {
    dirs: bool,
}

impl Restrict for Failing {
    fn restrict_dir(&self, _path: &Path) -> std::io::Result<()> {
        if self.dirs {
            Err(std::io::Error::other("refused"))
        } else {
            Ok(())
        }
    }

    fn restrict_file(&self, _path: &Path) -> std::io::Result<()> {
        Err(std::io::Error::other("refused"))
    }
}

#[test]
fn a_failure_to_restrict_permissions_is_an_error_not_a_warning() {
    let dir = tempfile::tempdir().expect("a folder");
    for failing_dirs in [false, true] {
        let path = dir
            .path()
            .join(format!("{failing_dirs}"))
            .join("session.sqlite");
        let error = RusqliteSession::open_with(&path, None, &Failing { dirs: failing_dirs })
            .err()
            .expect("a refusal");
        assert!(matches!(error, SessionStoreError::Permissions), "{error}");
    }
}

#[test]
fn a_session_inside_the_archive_or_on_a_network_path_is_refused() {
    let dir = tempfile::tempdir().expect("a folder");
    let inside = dir.path().join("session.sqlite");
    let error = RusqliteSession::open(&inside, Some(dir.path()))
        .err()
        .expect("refused");
    assert!(matches!(error, SessionStoreError::Location(_)));
    let network = Path::new("\\\\server\\share\\session.sqlite");
    assert!(matches!(
        RusqliteSession::open(network, None).err(),
        Some(SessionStoreError::Location(_))
    ));
    assert!(!inside.exists(), "nothing was created");
}

#[cfg(unix)]
#[test]
fn a_session_folder_with_wide_permissions_is_fixed_or_refused() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("a folder");
    let folder = dir.path().join("telegram");
    std::fs::create_dir_all(&folder).expect("created");
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).expect("set");
    let path = folder.join("session.sqlite");
    std::fs::write(&path, b"").expect("written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("set");

    let session = RusqliteSession::open(&path, None).expect("opened");
    assert_eq!(
        std::fs::metadata(&folder)
            .expect("meta")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        std::fs::metadata(&path).expect("meta").permissions().mode() & 0o077,
        0
    );
    run(async { session.set_home_dc_id(3).await.expect("saved") });
    session.harden_now().expect("hardened");
    for suffix in ["-wal", "-shm"] {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        if let Ok(meta) = std::fs::metadata(std::path::PathBuf::from(name)) {
            assert_eq!(meta.permissions().mode() & 0o077, 0, "{suffix}");
        }
    }
}

#[test]
fn secret_string_debug_prints_stars() {
    let secret = SecretString::new("correct horse battery staple");
    assert_eq!(format!("{secret:?}"), "SecretString(***)");
    assert_eq!(secret.expose(), "correct horse battery staple");
    let command = ServiceCommand::LoginPassword { password: secret };
    assert!(!format!("{command:?}").contains("horse"));
    let start = format!(
        "{:?}",
        ServiceCommand::LoginStart {
            phone: "+34600111222".to_string()
        }
    );
    let code = format!(
        "{:?}",
        ServiceCommand::LoginCode {
            code: "48151".to_string()
        }
    );
    assert!(
        !start.contains("600") && !code.contains("48151"),
        "{start} {code}"
    );
}

#[test]
fn a_wrong_code_keeps_the_code_step() {
    run(async {
        let h = harness(|_, _| {});
        h.gateway.script_login(false, "12345", None);
        let mut flow = LoginFlow::new(false);
        assert_eq!(
            flow.request_code(&*h.gateway, "+34600111222").await.step,
            LoginStep::NeedCode
        );
        let reply = flow.submit_code(&*h.gateway, "00000").await;
        assert_eq!(
            (reply.step, reply.problem),
            (LoginStep::NeedCode, Some("wrong_code"))
        );
        let reply = flow.submit_code(&*h.gateway, "12345").await;
        assert_eq!((reply.step, reply.problem), (LoginStep::Authorized, None));
    });
}

#[test]
fn password_required_moves_to_the_password_step() {
    run(async {
        let h = harness(|_, _| {});
        h.gateway.script_login(false, "12345", Some("hunter2"));
        let mut flow = LoginFlow::new(false);
        flow.request_code(&*h.gateway, "+34600111222").await;
        assert_eq!(
            flow.submit_code(&*h.gateway, "12345").await.step,
            LoginStep::NeedPassword
        );
        let wrong = flow
            .submit_password(&*h.gateway, SecretString::new("nope"))
            .await;
        assert_eq!(
            (wrong.step, wrong.problem),
            (LoginStep::NeedPassword, Some("wrong_password"))
        );
        let right = flow
            .submit_password(&*h.gateway, SecretString::new("hunter2"))
            .await;
        assert_eq!(right.step, LoginStep::Authorized);
    });
}

#[test]
fn the_password_is_not_kept_after_the_check() {
    run(async {
        let h = harness(|_, _| {});
        h.gateway.script_login(false, "12345", Some("hunter2"));
        let mut flow = LoginFlow::new(false);
        flow.request_code(&*h.gateway, "+34600111222").await;
        flow.submit_code(&*h.gateway, "12345").await;
        flow.submit_password(&*h.gateway, SecretString::new("hunter2"))
            .await;
        let kept = format!("{flow:?}");
        assert!(
            !kept.contains("hunter2") && !kept.contains("600111222"),
            "{kept}"
        );
        assert_eq!(
            std::mem::size_of::<LoginFlow>(),
            std::mem::size_of::<LoginStep>(),
            "the flow holds one step and nothing else"
        );
    });
}

#[test]
fn a_login_out_of_order_and_a_flood_wait_are_reported_not_acted_on() {
    run(async {
        let h = harness(|_, _| {});
        let mut flow = LoginFlow::new(false);
        let reply = flow.submit_code(&*h.gateway, "1").await;
        assert_eq!(reply.problem, Some(GatewayError::NoLoginInProgress.code()));
        h.gateway.fail("request_login_code", 1, Fault::Flood(77));
        let reply = flow.request_code(&*h.gateway, "+34600111222").await;
        assert_eq!(
            (reply.step, reply.problem, reply.wait_seconds),
            (LoginStep::NeedPhone, Some("flood_wait"), Some(77))
        );
    });
}
