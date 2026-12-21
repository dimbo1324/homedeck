use std::path::PathBuf;

use pretty_assertions::assert_eq;

use super::*;

fn write(dir: &tempfile::TempDir, text: &str) -> PathBuf {
    let path = dir.path().join("server.toml");
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn the_defaults_are_the_documented_ones() {
    let config = ServerConfig::default();
    assert_eq!(config.owner.timezone, DEFAULT_TIMEZONE);
    assert_eq!(config.digest.mode, DigestMode::Manual);
    assert_eq!(config.digest.top_n, 7);
    assert_eq!(config.digest.max_per_chat, 3);
    assert_eq!(config.digest.schedule.len(), 1);
    assert_eq!(config.digest.schedule[0].cron, "0 0 10 * * Sun");
    assert_eq!(config.relevance.threshold, 0.45);
    assert_eq!(config.search.rrf_k, 60.0);
    assert_eq!(config.search.max_results, 50);
    assert_eq!(config.agent.max_rounds, 8);
    assert_eq!(config.agent.answer_cache_similarity, 0.92);
    assert_eq!(config.gpu.night_window, "01:00-07:00");
}

#[test]
fn a_missing_file_is_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let config = ServerConfig::load(&dir.path().join("absent.toml")).unwrap();
    assert_eq!(config.digest.top_n, 7);
}

#[test]
fn a_partial_file_keeps_the_other_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "[search]\nrrf_k = 30.0\n");
    let config = ServerConfig::load(&path).unwrap();
    assert_eq!(config.search.rrf_k, 30.0);
    assert_eq!(config.search.max_results, 50);
    assert_eq!(config.agent.max_rounds, 8);
}

#[test]
fn a_file_that_does_not_parse_is_an_error_not_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "[owner\ntelegram_ids = ");
    assert!(matches!(
        ServerConfig::load(&path),
        Err(CommonError::Config(_))
    ));
}

#[test]
fn an_unknown_timezone_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "[owner]\ntimezone = \"Mars/Olympus\"\n");
    let error = ServerConfig::load(&path).unwrap_err().to_string();
    assert!(error.contains("owner.timezone"), "{error}");
}

#[test]
fn a_threshold_outside_zero_and_one_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    for value in ["1.5", "-0.1"] {
        let path = write(&dir, &format!("[relevance]\nthreshold = {value}\n"));
        let error = ServerConfig::load(&path).unwrap_err().to_string();
        assert!(error.contains("relevance.threshold"), "{error}");
    }
}

#[test]
fn a_digest_with_no_items_or_no_quota_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    for field in ["top_n", "max_per_chat"] {
        let path = write(&dir, &format!("[digest]\n{field} = 0\n"));
        assert!(ServerConfig::load(&path).is_err(), "{field}");
    }
}

#[test]
fn the_shipped_example_parses_and_says_what_it_documents() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../deploy/config/server.toml.example");
    let config = ServerConfig::load(&path).unwrap();
    assert_eq!(config.owner.telegram_ids, [123456789]);
    assert_eq!(config.digest.default_target, "@my_digest_channel");
    assert_eq!(config.digest.schedule.len(), 1);
    assert_eq!(
        config.digest.schedule[0].chats_tags,
        ["banks", "docs", "rent"]
    );
    assert_eq!(config.hot.trend_weeks, 8);
    assert_eq!(config.hot.weights.relevance, 2.0);
    assert_eq!(config.hot.penalties.service, 5.0);
    assert_eq!(config.linker.max_bytes, 5_000_000);
    assert_eq!(config.search.cache_seconds, 60);
    assert_eq!(config.agent.answer_cache_hours, 24);
    assert_eq!(config.backup, BackupConfig::default());
    assert_eq!(config.spending, SpendingConfig::default());
}

#[test]
fn the_owner_is_known_by_telegram_id() {
    let mut config = ServerConfig::default();
    config.owner.telegram_ids = vec![42];
    assert!(config.is_owner(42));
    assert!(!config.is_owner(43));
}

#[test]
fn the_zone_is_the_configured_one() {
    assert_eq!(
        ServerConfig::default().timezone().iana_name(),
        Some(DEFAULT_TIMEZONE)
    );
}

#[test]
fn schedule_overrides_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "[[schedules]]\nname = \"golden\"\nenabled = false\n");
    let config = ServerConfig::load(&path).unwrap();
    assert_eq!(config.schedules.len(), 1);
    assert_eq!(config.schedules[0].enabled, Some(false));
    assert_eq!(config.schedules[0].cron, None);
}

#[test]
fn the_mcp_hosts_default_to_loopback_and_the_service_name() {
    let config = ServerConfig::default();
    assert_eq!(
        config.mcp.allowed_hosts,
        vec!["localhost", "127.0.0.1", "::1", "agent"]
    );
    assert!(config.mcp.allowed_origins.is_empty());
}

#[test]
fn the_mcp_hosts_can_be_set_and_cannot_be_emptied() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "[mcp]\nallowed_hosts = [\"hd.tail.ts.net\"]\n");
    let config = ServerConfig::load(&path).unwrap();
    assert_eq!(config.mcp.allowed_hosts, vec!["hd.tail.ts.net"]);
    for text in [
        "[mcp]\nallowed_hosts = []\n",
        "[mcp]\nallowed_hosts = [\" \"]\n",
    ] {
        let path = write(&dir, text);
        assert!(ServerConfig::load(&path).is_err());
    }
}

#[test]
fn the_backup_defaults_are_four_gigabytes_fourteen_and_every_log() {
    let backup = ServerConfig::default().backup;
    assert_eq!(backup.max_volume_bytes, 4_000_000_000);
    assert_eq!(backup.keep, 14);
    assert_eq!(backup.keep_logs, 0);
}

#[test]
fn the_backup_section_is_read_and_its_limits_are_enforced() {
    let dir = tempfile::tempdir().unwrap();
    let ok = write(
        &dir,
        "[backup]\nmax_volume_bytes = 1_000_000\nkeep = 3\nkeep_logs = 30\n",
    );
    let config = ServerConfig::load(&ok).unwrap();
    assert_eq!(config.backup.max_volume_bytes, 1_000_000);
    assert_eq!(config.backup.keep, 3);
    assert_eq!(config.backup.keep_logs, 30);
    for bad in [
        "[backup]\nmax_volume_bytes = 999_999\n",
        "[backup]\nmax_volume_bytes = 4_000_000_001\n",
        "[backup]\nkeep = 0\n",
    ] {
        let path = write(&dir, bad);
        assert!(ServerConfig::load(&path).is_err(), "{bad}");
    }
}

#[test]
fn the_spending_section_is_read_with_its_per_alias_limits() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        &dir,
        "[spending]\npaid_aliases = [\"smart\"]\ndaily_tokens = 1000\nwarn_percent = 70\n\
         day_zone = \"owner\"\n[spending.limits]\nsmart = 250\n",
    );
    let config = ServerConfig::load(&path).unwrap();
    assert_eq!(config.spending.limit_for("smart"), Some(250));
    assert_eq!(config.spending.warn_percent, 70);
    assert_eq!(config.spending_zone().iana_name(), Some(DEFAULT_TIMEZONE));
}

#[test]
fn a_spending_section_with_an_unknown_alias_is_an_error_not_a_silent_default() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "[spending]\npaid_aliases = [\"gpt\"]\n");
    let error = ServerConfig::load(&path).unwrap_err().to_string();
    assert!(error.contains("spending"), "{error}");
}

#[test]
fn without_a_spending_section_the_zone_is_utc_and_nothing_is_limited() {
    let config = ServerConfig::default();
    assert_eq!(config.spending_zone().iana_name(), Some("UTC"));
    assert_eq!(config.spending.limit_for("smart"), None);
}

#[test]
fn the_retention_section_wins_over_the_old_backup_keys() {
    let dir = tempfile::tempdir().unwrap();
    let old = ServerConfig::load(&write(&dir, "[backup]\nkeep = 3\nkeep_logs = 30\n")).unwrap();
    assert_eq!((old.backups_kept(), old.log_archives_kept()), (3, 30));
    let both = ServerConfig::load(&write(
        &dir,
        "[backup]\nkeep = 3\nkeep_logs = 30\n[retention]\nbackups = 5\nlog_archives = 0\n",
    ))
    .unwrap();
    assert_eq!((both.backups_kept(), both.log_archives_kept()), (5, 0));
    let defaults = ServerConfig::default();
    assert_eq!(
        (defaults.backups_kept(), defaults.log_archives_kept()),
        (14, 0)
    );
}

#[test]
fn the_retention_section_is_read_and_checked() {
    let dir = tempfile::tempdir().unwrap();
    let config = ServerConfig::load(&write(
        &dir,
        "[retention]\nlink_pages_days = 7\ntranscripts_days = 365\nfigures_days = 730\n",
    ))
    .unwrap();
    assert_eq!(config.retention.link_pages_days, 7);
    assert_eq!(config.retention.transcripts_days, 365);
    assert_eq!(config.retention.reports_days, 0);
    for bad in [
        "[retention]\nbackups = 0\n",
        "[retention]\nlink_pages_days = 0\n",
        "[retention]\nspending_days = 99999999\n",
    ] {
        assert!(ServerConfig::load(&write(&dir, bad)).is_err());
    }
}

#[test]
fn the_secrets_section_is_read_and_checked() {
    let dir = tempfile::tempdir().unwrap();
    let config = ServerConfig::load(&write(
        &dir,
        "[secrets]\nwarn_days = 30\n[secrets.expires]\ngemini_api_key = \"2027-01-15\"\n",
    ))
    .unwrap();
    assert_eq!(config.secrets.warn_days, 30);
    assert_eq!(config.secrets.expiries().len(), 1);
    for bad in [
        "[secrets.expires]\nbot_token = \"soon\"\n",
        "[secrets.expires]\npg_password = \"2027-01-15\"\n",
    ] {
        assert!(ServerConfig::load(&write(&dir, bad)).is_err());
    }
}
