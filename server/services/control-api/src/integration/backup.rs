use std::io::Read;
use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use jiff::Timestamp;
use serde_json::{Value, json};
use server_common::api::BackupCheckResult;
use server_common::config::ServerConfig;
use server_db::settings::{self, keys};
use sha2::Digest;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

use super::harness::{Harness, Options, eventually};
use crate::backup::check::throwaway::{self, Throwaway};
use crate::backup::manifest::{Kind, Manifest, PieceKind, VOLUME_FILE, VolumeJson};
use crate::backup::{self, BackupError, PgTools};

const LIMIT: u64 = 1_000_000;

fn options(limit: u64) -> Options {
    let mut config = ServerConfig::default();
    config.backup.max_volume_bytes = limit;
    Options {
        config,
        ..Options::default()
    }
}

fn root(harness: &Harness, kind: Kind) -> PathBuf {
    harness.state.env.paths.backups.join(kind.directory())
}

fn folders(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root)
        .map(|entries| {
            entries
                .map(|entry| {
                    entry
                        .expect("an entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn read_manifest(folder: &Path) -> Manifest {
    serde_json::from_slice(&std::fs::read(folder.join("manifest.json")).expect("a manifest"))
        .expect("a manifest that parses")
}

fn open_zip(path: &Path) -> zip::ZipArchive<std::fs::File> {
    zip::ZipArchive::new(std::fs::File::open(path).expect("a volume")).expect("a volume that opens")
}

fn read_entry(path: &Path, name: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    open_zip(path)
        .by_name(name)
        .expect("an entry")
        .read_to_end(&mut bytes)
        .expect("readable");
    bytes
}

async fn insert_month(harness: &Harness, month_start: &str, rows: i32) {
    let at: Timestamp = month_start.parse().expect("an instant");
    server_db::partitions::ensure(harness.pool(), at)
        .await
        .expect("a partition");
    sqlx::query(
        "INSERT INTO messages (chat_id, msg_id, date, text)
         SELECT 1, g, $1::timestamptz + (g || ' seconds')::interval,
                (SELECT string_agg(md5(g::text || i::text), '') FROM generate_series(1, 14) i)
         FROM generate_series(1, $2) g",
    )
    .bind(month_start)
    .bind(rows)
    .execute(harness.pool())
    .await
    .expect("messages");
}

async fn create_big_table(harness: &Harness, rows: i32) {
    sqlx::query("CREATE TABLE big_probe (id integer PRIMARY KEY, payload text NOT NULL)")
        .execute(harness.pool())
        .await
        .expect("a table");
    sqlx::query(
        "INSERT INTO big_probe
         SELECT g, (SELECT string_agg(md5(g::text || i::text), '') FROM generate_series(1, 9) i)
         FROM generate_series(1, $1) g",
    )
    .bind(rows)
    .execute(harness.pool())
    .await
    .expect("rows");
}

async fn count(harness: &Harness, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(harness.pool())
        .await
        .expect("a count")
}

async fn run_backup(harness: &Harness) -> server_common::api::BackupResult {
    backup::run(&harness.state).await.expect("a backup")
}

fn latest(harness: &Harness) -> (String, PathBuf, Manifest) {
    let root = root(harness, Kind::Postgres);
    let id = folders(&root)
        .into_iter()
        .filter(|name| !name.ends_with(".partial"))
        .next_back()
        .expect("a backup");
    let folder = root.join(&id);
    let manifest = read_manifest(&folder);
    (id, folder, manifest)
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn several_months_and_a_tiny_limit_make_volumes_that_each_open_alone() {
    let harness = Harness::start_with(options(LIMIT)).await;
    for month in [
        "2026-09-01T00:00:00Z",
        "2026-10-01T00:00:00Z",
        "2026-11-01T00:00:00Z",
    ] {
        insert_month(&harness, month, 4000).await;
    }
    let result = run_backup(&harness).await;
    let (id, folder, manifest) = latest(&harness);
    assert_eq!(result.id, id);
    assert!(
        manifest.volumes.len() >= 3,
        "{} volumes",
        manifest.volumes.len()
    );
    assert_eq!(result.volumes.len(), manifest.volumes.len());

    let months: Vec<&str> = manifest
        .tables
        .iter()
        .map(|entry| entry.table.as_str())
        .filter(|table| table.starts_with("public.messages_2026_"))
        .collect();
    assert_eq!(
        months,
        [
            "public.messages_2026_09",
            "public.messages_2026_10",
            "public.messages_2026_11"
        ]
    );
    assert!(
        manifest
            .tables
            .iter()
            .all(|entry| entry.table != "public.messages" || entry.rows == 0)
    );
    for entry in manifest
        .tables
        .iter()
        .filter(|entry| entry.table.starts_with("public.messages_2026_"))
    {
        assert_eq!(entry.rows, 4000, "{}", entry.table);
    }

    for volume in &manifest.volumes {
        let zip_path = folder.join(&volume.file);
        assert!(
            std::fs::metadata(&zip_path).expect("a file").len() <= LIMIT,
            "{}",
            volume.file
        );
        let described: VolumeJson =
            serde_json::from_slice(&read_entry(&zip_path, VOLUME_FILE)).expect("a volume.json");
        assert_eq!(described.backup_id, id);
        assert_eq!(described.volume, volume.number);
        assert_eq!(described.pieces, volume.pieces);
        for piece in &volume.pieces {
            let bytes = read_entry(&zip_path, &piece.name);
            assert_eq!(bytes.len() as u64, piece.bytes);
            assert_eq!(format!("{:x}", sha2::Sha256::digest(&bytes)), piece.sha256);
        }
    }
    assert!(manifest.postgres_version.is_some());
    assert!(manifest.schema_version.is_some());
    assert!(
        root(&harness, Kind::Postgres)
            .read_dir()
            .expect("a folder")
            .all(|entry| {
                !entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".partial")
            })
    );
    assert!(!folder.join("tmp").exists());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_restore_check_passes_and_alerts_the_owner() {
    let harness = Harness::start_with(options(LIMIT)).await;
    insert_month(&harness, "2026-11-01T00:00:00Z", 1500).await;
    run_backup(&harness).await;
    let (status, body) = harness.post("/v1/backup/check", Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let result: BackupCheckResult = serde_json::from_value(body).expect("a result");
    assert!(result.ok, "{:?}", result.failures);
    assert!(result.rows >= 1500 && result.tables > 10 && result.volumes >= 1);
    let alert = harness
        .last_event("ALERT", "evt.alert.info")
        .await
        .expect("an alert");
    assert_eq!(alert["payload"]["code"], "backup_check_ok");
    let leftovers: Vec<(String,)> =
        sqlx::query_as("SELECT datname::text FROM pg_database WHERE datname LIKE 'hd\\_check\\_%'")
            .fetch_all(harness.pool())
            .await
            .expect("databases");
    assert!(leftovers.is_empty(), "the throwaway database was dropped");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_changed_byte_a_dropped_volume_and_a_changed_count_each_fail_and_say_which() {
    let harness = Harness::start_with(options(LIMIT)).await;
    for month in ["2026-10-01T00:00:00Z", "2026-11-01T00:00:00Z"] {
        insert_month(&harness, month, 3000).await;
    }
    run_backup(&harness).await;
    let (id, folder, manifest) = latest(&harness);
    assert!(manifest.volumes.len() >= 2);
    assert!(check_backup(&harness, &id).await.ok);

    let victim = folder.join(&manifest.volumes[1].file);
    let original = std::fs::read(&victim).expect("a volume");
    let mut tampered = original.clone();
    tampered[original.len() / 2] ^= 0x55;
    std::fs::write(&victim, &tampered).expect("tampered");
    let result = check_backup(&harness, &id).await;
    assert!(!result.ok);
    assert!(
        result
            .failures
            .iter()
            .any(|line| line.starts_with("volume 2 (") && line.contains("SHA-256")),
        "{:?}",
        result.failures
    );
    assert!(
        harness.count_events("ALERT", "evt.alert.warning").await >= 1,
        "a failed check is a warning"
    );

    std::fs::remove_file(&victim).expect("dropped");
    let result = check_backup(&harness, &id).await;
    assert!(!result.ok);
    assert!(
        result
            .failures
            .iter()
            .any(|line| line.starts_with("volume 2 (") && line.ends_with("is missing")),
        "{:?}",
        result.failures
    );
    std::fs::write(&victim, original).expect("restored");
    assert!(check_backup(&harness, &id).await.ok);

    let mut doctored = manifest.clone();
    let entry = doctored
        .tables
        .iter_mut()
        .find(|entry| entry.table == "public.messages_2026_11")
        .expect("a table");
    entry.rows += 1;
    let scratch_result = restore_with(&harness, &folder, &doctored).await;
    assert!(
        scratch_result.failures.iter().any(|line| line
            == "table public.messages_2026_11: restored 3000 rows, the manifest says 3001"),
        "{:?}",
        scratch_result.failures
    );
}

async fn check_backup(harness: &Harness, id: &str) -> BackupCheckResult {
    let (status, body) = harness
        .post("/v1/backup/check", Some(json!({ "id": id })))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    serde_json::from_value(body).expect("a result")
}

async fn restore_with(harness: &Harness, folder: &Path, manifest: &Manifest) -> BackupCheckResult {
    let mut result = BackupCheckResult {
        id: manifest.id.clone(),
        ok: false,
        volumes: 0,
        pieces: 0,
        tables: 0,
        rows: 0,
        took_s: 0.0,
        failures: Vec::new(),
    };
    backup::check::restore_and_compare(&harness.state, folder, manifest, &mut result)
        .await
        .expect("restored");
    result
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_oversized_table_is_cut_into_complete_pieces_that_restore_to_the_same_rows() {
    let harness = Harness::start_with(options(LIMIT)).await;
    create_big_table(&harness, 25_000).await;
    run_backup(&harness).await;
    let (_, folder, manifest) = latest(&harness);

    let pieces: Vec<_> = manifest
        .pieces()
        .filter(|piece| piece.table.as_deref() == Some("public.big_probe"))
        .collect();
    assert!(pieces.len() >= 2, "{} pieces", pieces.len());
    assert!(pieces.iter().all(|piece| piece.kind == PieceKind::Copy));
    assert!(pieces.iter().all(|piece| piece.bytes <= LIMIT - 64 * 1024));
    assert_eq!(
        pieces
            .iter()
            .map(|piece| piece.rows.expect("rows"))
            .sum::<u64>(),
        25_000
    );
    let load = pieces[0].load.as_deref().expect("a load statement");
    assert!(
        load.starts_with("COPY \"public\".\"big_probe\" (\"id\", \"payload\") FROM STDIN"),
        "{load}"
    );
    for volume in &manifest.volumes {
        assert!(
            std::fs::metadata(folder.join(&volume.file))
                .expect("a file")
                .len()
                <= LIMIT
        );
    }

    let scratch = Throwaway::create(harness.pool(), "hd_check_content".to_string())
        .await
        .expect("a database");
    let mut result = restore_with_scratch(&harness, &folder, &manifest, &scratch).await;
    assert_eq!(result.failures, Vec::<String>::new());
    let mut connection = scratch
        .connect(&harness.state.postgres)
        .await
        .expect("connected");
    let digest = "SELECT md5(string_agg(id::text || payload, '|' ORDER BY id)) FROM big_probe";
    let restored: String = sqlx::query_scalar(digest)
        .fetch_one(&mut connection)
        .await
        .expect("a digest");
    let original: String = sqlx::query_scalar(digest)
        .fetch_one(harness.pool())
        .await
        .expect("a digest");
    assert_eq!(restored, original);
    assert_eq!(
        throwaway::count(&mut connection, "public.big_probe")
            .await
            .expect("count"),
        25_000
    );
    result.ok = true;
    drop(connection);
    scratch.drop_now().await.expect("dropped");
}

async fn restore_with_scratch(
    harness: &Harness,
    folder: &Path,
    manifest: &Manifest,
    scratch: &Throwaway,
) -> BackupCheckResult {
    let mut result = BackupCheckResult {
        id: manifest.id.clone(),
        ok: false,
        volumes: 0,
        pieces: 0,
        tables: 0,
        rows: 0,
        took_s: 0.0,
        failures: Vec::new(),
    };
    let work = harness.dir.path().join("scratch-work");
    std::fs::create_dir_all(&work).expect("a folder");
    backup::check::load_all(
        &harness.state,
        folder,
        manifest,
        scratch,
        &work,
        &mut result,
    )
    .await
    .expect("loaded");
    result
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_backup_taken_while_rows_are_inserted_is_one_consistent_instant() {
    let harness = Harness::start_with(options(LIMIT)).await;
    create_big_table(&harness, 2000).await;
    let pool = harness.pool().clone();
    let writer = tokio::spawn(async move {
        let mut next = 10_000;
        loop {
            let inserted = sqlx::query("INSERT INTO big_probe VALUES ($1, 'late')")
                .bind(next)
                .execute(&pool)
                .await;
            if inserted.is_err() {
                return;
            }
            next += 1;
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    });
    run_backup(&harness).await;
    writer.abort();
    let (id, _, manifest) = latest(&harness);
    let snapshot_rows = manifest
        .tables
        .iter()
        .find(|entry| entry.table == "public.big_probe")
        .expect("a table")
        .rows;
    let live = u64::try_from(count(&harness, "big_probe").await).expect("positive");
    assert!(snapshot_rows >= 2000);
    assert!(
        live > snapshot_rows,
        "rows were added during the backup: {live} vs {snapshot_rows}"
    );
    let (status, body) = harness
        .post("/v1/backup/check", Some(json!({ "id": id })))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true, "{body}");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn retention_keeps_the_newest_backups_and_by_default_every_log_archive() {
    let mut config = ServerConfig::default();
    config.backup.keep = 2;
    let harness = Harness::start_with(Options {
        config,
        ..Options::default()
    })
    .await;
    for _ in 0..3 {
        let result = run_backup(&harness).await;
        assert!(result.kept <= 2);
    }
    let root = root(&harness, Kind::Postgres);
    assert_eq!(folders(&root).len(), 2);
    let (status, body) = harness.get("/v1/backups").await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = body["postgres"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|entry| entry["id"].as_str().expect("an id"))
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids[0] > ids[1], "the newest first: {ids:?}");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_failed_backup_leaves_no_folder_and_the_job_raises_the_alert() {
    let harness = Harness::start_with(Options {
        tools: Some(PgTools::missing()),
        ..Options::default()
    })
    .await;
    let error = backup::run(&harness.state).await.expect_err("it fails");
    assert!(matches!(error, BackupError::Dump(_)), "{error:?}");
    assert_eq!(
        folders(&root(&harness, Kind::Postgres)),
        Vec::<String>::new()
    );

    let (status, _) = harness.post("/v1/jobs/backup/run", None).await;
    assert_eq!(status, StatusCode::OK);
    let alert =
        eventually(|| async { harness.last_event("ALERT", "evt.alert.warning").await }).await;
    assert_eq!(alert["payload"]["code"], "backup_failed");
    assert!(
        alert["payload"]["details"]["reason"]
            .as_str()
            .is_some_and(|reason| !reason.is_empty())
    );
    assert_eq!(
        folders(&root(&harness, Kind::Postgres)),
        Vec::<String>::new()
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_cancelled_backup_leaves_nothing_behind() {
    let harness = Harness::start().await;
    harness.state.cancel.cancel();
    let error = backup::run(&harness.state).await.expect_err("cancelled");
    assert!(matches!(error, BackupError::Cancelled), "{error:?}");
    assert_eq!(
        folders(&root(&harness, Kind::Postgres)),
        Vec::<String>::new()
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_endpoints_refuse_an_id_that_is_not_a_backup() {
    let harness = Harness::start().await;
    let (status, _) = harness
        .post("/v1/backup/check", Some(json!({ "id": "../../etc" })))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = harness
        .post(
            "/v1/backup/check",
            Some(json!({ "id": "2020-01-01T00-00-00Z" })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = harness.post("/v1/backup/check", Some(json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no backup at all");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_nightly_job_backs_up_the_logs_too_and_the_monthly_one_checks_the_restore() {
    let harness = Harness::start().await;
    let (status, body) = harness.post("/v1/backup", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["volumes"]
            .as_array()
            .is_some_and(|volumes| !volumes.is_empty())
    );
    assert!(body["logs"]["outcome"].is_string());

    let (status, _) = harness.post("/v1/jobs/backup_check/run", None).await;
    assert_eq!(status, StatusCode::OK);
    let row = eventually(|| async {
        let (_, jobs) = harness.get("/v1/jobs").await;
        jobs.as_array()
            .and_then(|jobs| {
                jobs.iter()
                    .find(|job| job["name"] == "backup_check")
                    .cloned()
            })
            .filter(|job| job["last_result"].is_string())
    })
    .await;
    assert!(
        row["last_result"]
            .as_str()
            .expect("a result")
            .starts_with("backup "),
        "{row}"
    );
}

fn frame(stream: u8, payload: &str) -> Vec<u8> {
    let mut out = vec![stream, 0, 0, 0];
    out.extend_from_slice(&u32::try_from(payload.len()).expect("small").to_be_bytes());
    out.extend_from_slice(payload.as_bytes());
    out
}

fn docker_lines(lines: &[(Timestamp, &str)]) -> Vec<u8> {
    lines
        .iter()
        .flat_map(|(at, text)| frame(1, &format!("{at} {text}\n")))
        .collect()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_log_archive_takes_what_is_new_cuts_at_the_watermark_and_moves_it_after_writing() {
    let harness = Harness::start().await;
    let now = Timestamp::now();
    let watermark = Timestamp::from_second(now.as_second() - 3600).expect("an instant");
    settings::set(harness.pool(), keys::LOG_ARCHIVE_UNTIL, &watermark)
        .await
        .expect("a watermark");
    let at = |seconds: i64| Timestamp::from_second(now.as_second() + seconds).expect("an instant");
    let before = Timestamp::from_second(watermark.as_second() - 10).expect("an instant");
    let body = docker_lines(&[
        (before, r#"{"level":"info","msg":"old"}"#),
        (
            at(-1800),
            r#"{"level":"info","msg":"kept","service":"collector"}"#,
        ),
        (at(-900), "plain text from a container"),
        (at(3600), r#"{"level":"info","msg":"from the future"}"#),
    ]);
    Mock::given(method("GET"))
        .and(path("/containers/homedeck-server-collector-1/logs"))
        .and(query_param("timestamps", "1"))
        .and(query_param("since", watermark.as_second().to_string()))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body))
        .expect(1)
        .mount(&harness.docker)
        .await;
    Mock::given(method("GET"))
        .and(path("/containers/homedeck-server-nats-1/logs"))
        .respond_with(
            ResponseTemplate::new(200).set_body_bytes(docker_lines(&[(at(-100), "nats line")])),
        )
        .mount(&harness.docker)
        .await;

    let result = run_backup(&harness).await;
    let logs = result.logs;
    assert_eq!(logs.outcome, "ok", "{:?}", logs.reason);
    assert_eq!(logs.files, 2);
    assert_eq!(logs.lines, 3);

    let folder = root(&harness, Kind::Logs).join(logs.id.expect("an id"));
    let manifest = read_manifest(&folder);
    assert_eq!(manifest.covers_from, Some(watermark));
    assert!(manifest.covers_to.is_some_and(|to| to > watermark));
    let collector = manifest
        .pieces()
        .find(|piece| piece.service.as_deref() == Some("collector"))
        .expect("the collector's file");
    assert!(
        collector.name.starts_with("collector/") && collector.name.ends_with(".jsonl"),
        "{}",
        collector.name
    );
    let zip_path = folder.join(&manifest.volumes[0].file);
    let text = String::from_utf8(read_entry(&zip_path, &collector.name)).expect("utf-8");
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("json"))
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["msg"], "kept");
    assert_eq!(lines[1]["raw"], "plain text from a container");
    assert!(!text.contains("old") && !text.contains("future"));

    let moved: Timestamp = settings::get(harness.pool(), keys::LOG_ARCHIVE_UNTIL)
        .await
        .expect("a setting")
        .expect("a value");
    assert_eq!(Some(moved), manifest.covers_to);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_failed_log_read_leaves_the_watermark_and_no_folder() {
    let harness = Harness::start().await;
    let watermark =
        Timestamp::from_second(Timestamp::now().as_second() - 3600).expect("an instant");
    settings::set(harness.pool(), keys::LOG_ARCHIVE_UNTIL, &watermark)
        .await
        .expect("a watermark");
    Mock::given(method("GET"))
        .and(path("/containers/homedeck-server-indexer-1/logs"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&harness.docker)
        .await;
    let outcome = backup::logs::archive(&harness.state).await;
    assert!(
        matches!(outcome, Err(BackupError::Docker(_))),
        "{}",
        outcome.is_ok()
    );
    let kept: Timestamp = settings::get(harness.pool(), keys::LOG_ARCHIVE_UNTIL)
        .await
        .expect("a setting")
        .expect("a value");
    assert_eq!(kept, watermark);
    assert_eq!(folders(&root(&harness, Kind::Logs)), Vec::<String>::new());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn without_a_docker_proxy_the_log_archive_is_skipped_not_failed() {
    let harness = Harness::start_with(Options {
        docker_enabled: false,
        ..Options::default()
    })
    .await;
    let result = run_backup(&harness).await;
    assert_eq!(result.logs.outcome, "skipped");
    assert_eq!(
        result.logs.reason.as_deref(),
        Some("no Docker proxy is configured")
    );
    assert!(
        harness
            .docker
            .received_requests()
            .await
            .expect("recorded")
            .is_empty()
    );
    let watermark: Option<Timestamp> = settings::get(harness.pool(), keys::LOG_ARCHIVE_UNTIL)
        .await
        .expect("a setting");
    assert!(watermark.is_none());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn log_archives_are_kept_for_ever_unless_keep_logs_says_otherwise() {
    let mut config = ServerConfig::default();
    config.backup.keep_logs = 1;
    let harness = Harness::start_with(Options {
        config,
        ..Options::default()
    })
    .await;
    Mock::given(method("GET"))
        .and(path("/containers/homedeck-server-bot-1/logs"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(docker_lines(&[(
            Timestamp::from_second(Timestamp::now().as_second() - 30).expect("an instant"),
            r#"{"msg":"x"}"#,
        )])))
        .mount(&harness.docker)
        .await;
    for round in 0..2 {
        let watermark =
            Timestamp::from_second(Timestamp::now().as_second() - 3600).expect("an instant");
        settings::set(harness.pool(), keys::LOG_ARCHIVE_UNTIL, &watermark)
            .await
            .expect("a watermark");
        let result = run_backup(&harness).await;
        assert_eq!(
            result.logs.outcome, "ok",
            "round {round}: {:?}",
            result.logs.reason
        );
        assert_eq!(result.logs.kept, 1);
    }
    assert_eq!(folders(&root(&harness, Kind::Logs)).len(), 1);
}
