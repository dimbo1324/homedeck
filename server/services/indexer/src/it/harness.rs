use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use server_common::bus::Bus;
use server_common::env::{DataPaths, NatsEnv, PostgresEnv};
use server_common::secret::SecretString;
use server_common::storage::{ArchiveState, Kind, PartEntry, PartMeta, Registry};
use sqlx::PgPool;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::engine::Engine;
use crate::parts::Site;

pub(super) const CHAT: i64 = -1001;
pub(super) const FOLDER: &str = "example_-1001";
pub(super) const INSTALLATION: &str = "inst-01";

pub(super) struct Env {
    _postgres: ContainerAsync<GenericImage>,
    _nats: ContainerAsync<GenericImage>,
    pub(super) pool: PgPool,
    pub(super) bus: Bus,
    pub(super) archive: tempfile::TempDir,
    pub(super) config: tempfile::TempDir,
    pub(super) parts: tempfile::TempDir,
    pub(super) engine: Arc<Engine>,
}

impl Env {
    /// A fresh database with the migrations applied and a NATS server; the streams only
    /// when `with_streams` (a missing stream is how a crash between commit and publish is
    /// simulated).
    pub(super) async fn start(with_streams: bool) -> Self {
        let postgres = GenericImage::new("pgvector/pgvector", "pg17")
            .with_exposed_port(5432.tcp())
            .with_wait_for(WaitFor::message_on_stderr(
                "database system is ready to accept connections",
            ))
            .with_env_var("POSTGRES_PASSWORD", "postgres")
            .start()
            .await
            .unwrap();
        let nats = GenericImage::new("nats", "2.11")
            .with_exposed_port(4222.tcp())
            .with_wait_for(WaitFor::message_on_stderr("Server is ready"))
            .with_cmd(["-js"])
            .start()
            .await
            .unwrap();
        let pg_port = postgres.get_host_port_ipv4(5432).await.unwrap();
        let nats_port = nats.get_host_port_ipv4(4222).await.unwrap();
        let pool = server_db::connect(
            &PostgresEnv {
                host: "127.0.0.1".into(),
                port: pg_port,
                user: "postgres".into(),
                database: "postgres".into(),
                password: SecretString::new("postgres"),
                max_connections: 4,
            },
            "indexer-test",
        )
        .await
        .unwrap();
        server_db::migrate(&pool).await.unwrap();
        let bus = Bus::connect(
            &NatsEnv {
                url: format!("nats://127.0.0.1:{nats_port}"),
                user: None,
                password: None,
            },
            "indexer",
        )
        .await
        .unwrap();
        if with_streams {
            bus.ensure_streams().await.unwrap();
        }
        let archive = tempfile::tempdir().unwrap();
        let config_dir = tempfile::tempdir().unwrap();
        let parts = tempfile::tempdir().unwrap();
        let site = Site {
            paths: DataPaths {
                archive: archive.path().to_path_buf(),
                config: config_dir.path().to_path_buf(),
                exports: config_dir.path().join("exports"),
                backups: config_dir.path().join("backups"),
                models: config_dir.path().join("models"),
                session: config_dir.path().join("session"),
            },
            parts_root: parts.path().to_path_buf(),
        };
        let config = Config {
            poll: Duration::from_secs(1),
            sweep: Duration::from_secs(1),
            batch_records: 10,
            publish_concurrency: 4,
        };
        let engine = Arc::new(Engine::new(pool.clone(), bus.clone(), config, site));
        Self {
            _postgres: postgres,
            _nats: nats,
            pool,
            bus,
            archive,
            config: config_dir,
            parts,
            engine,
        }
    }

    /// The archive folder of a part, as the engine sees it.
    pub(super) fn archive_of(&self, part: u32) -> PathBuf {
        if part == 1 {
            self.archive.path().to_path_buf()
        } else {
            self.parts.path().join(part.to_string()).join("archive")
        }
    }

    /// Opens part `number` as the host script would: its folders and a `part.json`.
    pub(super) fn open_part(&self, number: u32, state: ArchiveState) {
        let root = self.parts.path().join(number.to_string());
        for kind in Kind::ALL {
            std::fs::create_dir_all(root.join(kind.as_str())).unwrap();
        }
        let mut meta = PartMeta::new(
            number,
            INSTALLATION,
            "2026-12-01T00:00:00Z".parse().unwrap(),
        );
        meta.archive = state;
        meta.write(&root.join("part.json")).unwrap();
    }

    pub(super) fn write_registry(&self, parts: &[(u32, bool)], active: u32) {
        let mut registry = Registry::single();
        registry.installation = INSTALLATION.to_string();
        for (number, attached) in parts.iter().filter(|(number, _)| *number != 1) {
            registry = registry
                .with_part(PartEntry {
                    number: *number,
                    host_path: format!("E:/part-{number}"),
                    opened_at: "2026-12-01T00:00:00Z".parse().unwrap(),
                    attached: *attached,
                })
                .unwrap();
        }
        registry
            .with_active(Kind::Archive, active)
            .unwrap()
            .write(&self.config.path().join("storage.toml"))
            .unwrap();
    }

    pub(super) async fn pass(&self) {
        self.engine
            .pass(true, &CancellationToken::new())
            .await
            .unwrap();
    }

    pub(super) fn folder(&self) -> PathBuf {
        self.folder_in(1)
    }

    pub(super) fn folder_in(&self, part: u32) -> PathBuf {
        self.archive_of(part).join(FOLDER)
    }

    /// Writes a chat folder: the parts, and a `state.json` whose chunks are computed from
    /// them. Parts not named are removed, as a trim would leave it.
    pub(super) fn write_chat(&self, parts: &[(&str, Vec<String>)]) {
        self.write_chat_in(1, parts);
    }

    pub(super) fn write_chat_in(&self, part: u32, parts: &[(&str, Vec<String>)]) {
        let folder = self.folder_in(part);
        std::fs::create_dir_all(&folder).unwrap();
        for entry in std::fs::read_dir(&folder).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            if name.ends_with(".jsonl")
                && !parts.iter().any(|(key, _)| format!("{key}.jsonl") == name)
            {
                std::fs::remove_file(folder.join(&name)).unwrap();
            }
        }
        let mut chunks = BTreeMap::new();
        for (key, lines) in parts {
            let body: String = lines.iter().map(|line| format!("{line}\n")).collect();
            std::fs::write(folder.join(format!("{key}.jsonl")), &body).unwrap();
            let ids: Vec<i64> = lines
                .iter()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .filter(|value| value["kind"] == "message")
                .filter_map(|value| value["msg_id"].as_i64())
                .collect();
            chunks.insert(
                (*key).to_string(),
                serde_json::json!({
                    "records": lines.len(),
                    "first_id": ids.iter().min().copied().unwrap_or(0),
                    "last_id": ids.iter().max().copied().unwrap_or(0),
                    "bytes": body.len(),
                }),
            );
        }
        let state = serde_json::json!({
            "v": 1, "chat_id": CHAT, "title": "Example group", "username": "example_group",
            "phase": "live", "last_id": 0, "floor_id": 0, "floor_reason": null,
            "last_recheck_at": null, "newest_date": null,
            "backfill": {"done": true, "head_id": 0, "oldest_done_id": 0, "started_at": null},
            "chunks": chunks, "updated_at": "2026-12-01T00:00:00Z",
        });
        std::fs::write(
            folder.join("state.json"),
            serde_json::to_string_pretty(&state).unwrap(),
        )
        .unwrap();
    }

    pub(super) fn write_file(&self, relative: &str, content: &[u8]) {
        self.write_file_in(1, relative, content);
    }

    pub(super) fn write_file_in(&self, part: u32, relative: &str, content: &[u8]) {
        let path = self.folder_in(part).join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    pub(super) async fn scalar<T>(&self, sql: &'static str) -> T
    where
        T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send + Unpin,
    {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }

    /// Every message of a stream, oldest first, as `(subject, envelope id)`.
    pub(super) async fn stream(&self, name: &str) -> Vec<(String, String)> {
        let stream = self.bus.jetstream().get_stream(name).await.unwrap();
        let state = stream.get_info().await.unwrap().state;
        let mut seen = Vec::new();
        for sequence in state.first_sequence..=state.last_sequence {
            let Ok(raw) = stream.get_raw_message(sequence).await else {
                continue;
            };
            let envelope: Value = serde_json::from_slice(&raw.payload).unwrap();
            seen.push((
                raw.subject.to_string(),
                envelope["id"].as_str().unwrap().to_string(),
            ));
        }
        seen
    }
}

pub(super) fn message(msg_id: i64, date: &str, text: &str) -> String {
    serde_json::json!({
        "v": 1, "kind": "message", "source": "telegram", "chat_id": CHAT, "msg_id": msg_id,
        "date": date, "edit_date": null, "fetched_at": date, "sender_id": 7,
        "sender_name": null, "sender_username": null, "text": text, "reply_to_msg_id": null,
        "topic_id": null, "grouped_id": null, "forwarded": false, "service": null,
        "link": null, "media": null,
    })
    .to_string()
}

pub(super) fn voice_message(msg_id: i64, date: &str) -> String {
    let mut value: Value = serde_json::from_str(&message(msg_id, date, "")).unwrap();
    value["media"] = serde_json::json!({
        "type": "voice", "mime": "audio/ogg", "size": 11, "duration": 3,
        "width": null, "height": null, "file_name": null, "file": null,
    });
    value.to_string()
}

pub(super) fn saved(msg_id: i64, file: &str, fetched: &str) -> String {
    serde_json::json!({
        "v": 1, "kind": "media_saved", "chat_id": CHAT, "msg_id": msg_id, "file": file,
        "fetched_at": fetched,
    })
    .to_string()
}

pub(super) fn edit(msg_id: i64, at: &str, text: &str) -> String {
    serde_json::json!({
        "v": 1, "kind": "edit", "chat_id": CHAT, "msg_id": msg_id, "edit_date": at,
        "text": text, "media": null, "detected_by": "event", "fetched_at": at,
    })
    .to_string()
}

pub(super) fn delete(ids: &[i64], at: &str) -> String {
    serde_json::json!({
        "v": 1, "kind": "delete", "chat_id": CHAT, "msg_ids": ids, "detected_by": "recheck",
        "fetched_at": at,
    })
    .to_string()
}
