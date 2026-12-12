mod checks;
mod client_start;
mod gateway;
mod mapper;
mod session;

fn main() {}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use grammers_client::session::Session;
    use grammers_client::session::types::{
        ChannelKind, ChannelState, DcOption, PeerAuth, PeerId, PeerInfo, UpdateState, UpdatesState,
    };

    use crate::session::RusqliteSession;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn session_round_trip_survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.sqlite");
        let rt = runtime();
        rt.block_on(async {
            let s = RusqliteSession::open(&path).unwrap();
            assert_eq!(s.home_dc_id().unwrap(), 2);
            assert!(s.dc_option(4).unwrap().is_some());
            assert!(s.peer(PeerId::self_user()).await.unwrap().is_none());

            s.set_home_dc_id(4).await.unwrap();
            let mut dc = s.dc_option(4).unwrap().unwrap();
            dc.auth_key = Some([7u8; 256]);
            s.set_dc_option(&dc).await.unwrap();

            s.cache_peer(PeerInfo::User {
                id: 42,
                auth: Some(PeerAuth::from_hash(99)),
                bot: Some(false),
                is_self: Some(true),
            })
            .await
            .unwrap();
            s.cache_peers(vec![
                PeerInfo::Chat { id: 5 },
                PeerInfo::Channel {
                    id: 1234567890,
                    auth: Some(PeerAuth::from_hash(-77)),
                    kind: Some(ChannelKind::Megagroup),
                },
            ])
            .await
            .unwrap();
            s.cache_peer(PeerInfo::Channel {
                id: 1234567890,
                auth: None,
                kind: None,
            })
            .await
            .unwrap();

            s.set_update_state(UpdateState::All(UpdatesState {
                pts: 10,
                qts: 2,
                date: 1000,
                seq: 3,
                channels: vec![ChannelState {
                    id: 1234567890,
                    pts: 55,
                }],
            }))
            .await
            .unwrap();
            s.set_update_state(UpdateState::Channel {
                id: 1234567890,
                pts: 56,
            })
            .await
            .unwrap();
            s.set_update_state(UpdateState::Primary {
                pts: 11,
                date: 1001,
                seq: 4,
            })
            .await
            .unwrap();
        });
        drop(rt);

        let rt = runtime();
        rt.block_on(async {
            let s = RusqliteSession::open(&path).unwrap();
            assert_eq!(s.home_dc_id().unwrap(), 4);
            assert_eq!(s.dc_option(4).unwrap().unwrap().auth_key, Some([7u8; 256]));
            let me = s.peer(PeerId::self_user()).await.unwrap().unwrap();
            assert_eq!(
                me,
                PeerInfo::User {
                    id: 42,
                    auth: Some(PeerAuth::from_hash(99)),
                    bot: Some(false),
                    is_self: Some(true)
                }
            );
            let channel = s
                .peer(PeerId::channel(1234567890).unwrap())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                channel,
                PeerInfo::Channel {
                    id: 1234567890,
                    auth: Some(PeerAuth::from_hash(-77)),
                    kind: Some(ChannelKind::Megagroup)
                }
            );
            assert_eq!(
                PeerId::channel(1234567890).unwrap().bot_api_dialog_id(),
                Some(-1001234567890)
            );
            assert_eq!(PeerId::chat(5).unwrap().bot_api_dialog_id(), Some(-5));
            assert!(s.peer(PeerId::chat(5).unwrap()).await.unwrap().is_some());
            let r = s
                .peer_ref(PeerId::channel(1234567890).unwrap())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(r.auth.hash(), -77);
            let st = s.updates_state().await.unwrap();
            assert_eq!((st.pts, st.qts, st.date, st.seq), (11, 2, 1001, 4));
            assert_eq!(
                st.channels,
                vec![ChannelState {
                    id: 1234567890,
                    pts: 56
                }]
            );
        });
    }

    #[test]
    fn offline_lifecycle_on_current_thread_runtime() {
        use crate::client_start::{connection_params, start};
        let rt = runtime();
        rt.block_on(async {
            let s = Arc::new(RusqliteSession::open_in_memory().unwrap());
            let mut conn = start(s, 12345, connection_params(None));
            let stream = conn.update_stream(true).await.unwrap();
            conn.shutdown(Some(&stream)).await.unwrap();
        });
    }

    #[test]
    fn fuzz_erase_session() {
        let s = Arc::new(RusqliteSession::open_in_memory().unwrap());
        let _erased: Arc<grammers_client::session::storages::ErasedSession> =
            grammers_client::session::storages::erase(s);
    }
}
