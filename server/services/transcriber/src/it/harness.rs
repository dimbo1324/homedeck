use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use serde_json::Value;
use server_common::bus::Bus;
use server_common::env::{DataPaths, NatsEnv, PostgresEnv};
use server_common::events::{MediaJob, MediaType};
use server_common::secret::SecretString;
use server_common::storage::{Kind, PartEntry, PartMeta, Registry, media_path};
use sqlx::PgPool;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tokio_util::sync::CancellationToken;

use crate::config::EngineConfig;
use crate::worker::Worker;

pub(super) struct Env {
    _postgres: ContainerAsync<GenericImage>,
    _nats: ContainerAsync<GenericImage>,
    pub(super) pool: PgPool,
    pub(super) bus: Bus,
    pub(super) dir: tempfile::TempDir,
    pub(super) worker: Arc<Worker>,
}

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

impl Env {
    /// `engine_body` is the fake CrispASR's script; it runs with the real arguments.
    pub(super) async fn start(engine_body: &str) -> Self {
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
        let pool = server_db::connect(
            &PostgresEnv {
                host: "127.0.0.1".into(),
                port: postgres.get_host_port_ipv4(5432).await.unwrap(),
                user: "postgres".into(),
                database: "postgres".into(),
                password: SecretString::new("postgres"),
                max_connections: 4,
            },
            "transcriber-test",
        )
        .await
        .unwrap();
        server_db::migrate(&pool).await.unwrap();
        let nats_port = nats.get_host_port_ipv4(4222).await.unwrap();
        let bus = Bus::connect(
            &NatsEnv {
                url: format!("nats://127.0.0.1:{nats_port}"),
                user: None,
                password: None,
            },
            "transcriber",
        )
        .await
        .unwrap();
        bus.ensure_streams().await.unwrap();

        let dir = tempfile::tempdir().unwrap();
        let models = dir.path().join("models");
        let archive = dir.path().join("archive");
        std::fs::create_dir_all(&models).unwrap();
        std::fs::create_dir_all(archive.join("chat/media")).unwrap();
        for model in [
            "gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf",
            "ggml-large-v3-q5_0.bin",
            "ggml-silero-v6.2.0.bin",
        ] {
            std::fs::write(models.join(model), b"model").unwrap();
        }
        let ffmpeg = dir.path().join("ffmpeg");
        script(&ffmpeg, r#"for last; do :; done; echo wav > "$last""#);
        let ffprobe = dir.path().join("ffprobe");
        script(&ffprobe, r#"echo '{"format":{"duration":"30"}}'"#);
        let crispasr = dir.path().join("crispasr");
        script(
            &crispasr,
            &format!(
                "echo ran >> {}/engine-runs\n{engine_body}",
                dir.path().display()
            ),
        );
        let tmp = dir.path().join("tmp");
        std::fs::create_dir_all(&tmp).unwrap();
        let engine = EngineConfig {
            crispasr,
            ffmpeg,
            ffprobe,
            models_dir: models,
            russian_model: "gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf".into(),
            general_model: "ggml-large-v3-q5_0.bin".into(),
            vad_model: "ggml-silero-v6.2.0.bin".into(),
            threads: 1,
            temp_dir: tmp,
        };
        let worker = Arc::new(Worker {
            pool: pool.clone(),
            bus: bus.clone(),
            engine,
            paths: DataPaths {
                archive,
                config: dir.path().join("config"),
                exports: dir.path().join("exports"),
                backups: dir.path().join("backups"),
                models: dir.path().join("models"),
                session: dir.path().join("session"),
            },
            parts_root: dir.path().join("parts"),
            server_toml: dir.path().join("server.toml"),
            cancel: CancellationToken::new(),
        });
        Self {
            _postgres: postgres,
            _nats: nats,
            pool,
            bus,
            dir,
            worker,
        }
    }

    /// The fake engine's result: the text it "hears".
    pub(super) const ANSWER: &'static str = r#"while [ $# -gt 0 ]; do [ "$1" = "-of" ] && base="$2"; shift; done
printf '{"result":{"language":"ru"},"transcription":[{"text":" привет мир "}]}' > "$base.json""#;

    pub(super) fn server_toml(&self, window: &str, max_minutes: u32) {
        std::fs::write(
            self.dir.path().join("server.toml"),
            format!(
                "[gpu]\nnight_window = \"{window}\"\nvoice_max_minutes_daytime = {max_minutes}\n"
            ),
        )
        .unwrap();
    }

    pub(super) fn engine_runs(&self) -> usize {
        std::fs::read_to_string(self.dir.path().join("engine-runs"))
            .map_or(0, |text| text.lines().count())
    }

    /// Part 2 as the host script opens it, in the registry and on disk; `attached` false leaves
    /// it in the registry but not mounted, as after a `detach`.
    pub(super) fn open_part_two(&self, attached: bool) {
        let root = self.dir.path().join("parts/2");
        for kind in Kind::ALL {
            std::fs::create_dir_all(root.join(kind.as_str())).unwrap();
        }
        std::fs::create_dir_all(root.join("archive/chat/media")).unwrap();
        std::fs::create_dir_all(self.dir.path().join("config")).unwrap();
        PartMeta::new(2, "inst", "2026-12-01T00:00:00Z".parse().unwrap())
            .write(&root.join("part.json"))
            .unwrap();
        let mut registry = Registry::single();
        registry.installation = "inst".to_string();
        registry
            .with_part(PartEntry {
                number: 2,
                host_path: "E:/part-2".to_string(),
                opened_at: "2026-12-01T00:00:00Z".parse().unwrap(),
                attached,
            })
            .unwrap()
            .write(&self.dir.path().join("config/storage.toml"))
            .unwrap();
    }

    /// The disk of part 2 is pulled out: its folder is gone from the container.
    pub(super) fn pull_part_two(&self) {
        std::fs::remove_dir_all(self.dir.path().join("parts/2")).unwrap();
    }

    /// A recording whose file is in part 2 (`recording` makes one in part 1).
    pub(super) fn recording_in_part_two(&self, msg_id: i64, content: &[u8]) -> MediaJob {
        let relative = format!("chat/media/{msg_id}.ogg");
        let folder = self.dir.path().join("parts/2/archive/chat/media");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(format!("{msg_id}.ogg")), content).unwrap();
        MediaJob {
            file_path: media_path(2, &relative),
            ..self.recording_job(msg_id, content, relative)
        }
    }

    pub(super) fn recording(&self, msg_id: i64, content: &[u8]) -> MediaJob {
        let relative = format!("chat/media/{msg_id}.ogg");
        std::fs::write(self.worker.paths.archive.join(&relative), content).unwrap();
        self.recording_job(msg_id, content, relative)
    }

    fn recording_job(&self, msg_id: i64, content: &[u8], relative: String) -> MediaJob {
        MediaJob {
            chat_id: -1001,
            msg_id,
            date: format!("2026-12-{:02}T10:00:00Z", 1 + msg_id % 20)
                .parse()
                .unwrap(),
            media_type: MediaType::Voice,
            file_path: relative,
            sha256: format!("{:064x}", msg_id * 7919 + content.len() as i64),
            mime: Some("audio/ogg".into()),
            size: Some(content.len() as u64),
            duration_s: None,
            grouped_id: None,
            lang_hint: Some("ru".into()),
            candidate: false,
        }
    }

    pub(super) async fn scalar<T>(&self, sql: &'static str) -> T
    where
        T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send + Unpin,
    {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }

    pub(super) async fn enrich_events(&self) -> Vec<(String, Value)> {
        let stream = self.bus.jetstream().get_stream("ENRICH").await.unwrap();
        let state = stream.get_info().await.unwrap().state;
        let mut seen = Vec::new();
        for sequence in state.first_sequence..=state.last_sequence {
            if let Ok(raw) = stream.get_raw_message(sequence).await {
                seen.push((
                    raw.subject.to_string(),
                    serde_json::from_slice(&raw.payload).unwrap(),
                ));
            }
        }
        seen
    }
}
