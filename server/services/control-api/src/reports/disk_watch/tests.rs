use pretty_assertions::assert_eq;

use super::*;

const GIB: u64 = 1024 * 1024 * 1024;

fn volume(roles: &[&'static str], total: u64, free: u64) -> Volume {
    Volume {
        key: roles.join("+"),
        roles: roles.to_vec(),
        total_bytes: total,
        free_bytes: free,
    }
}

fn sizes(archive: Option<u64>, backups: Option<u64>, exports: Option<u64>) -> Sizes {
    Sizes {
        archive,
        backups,
        exports,
        database: Some(GIB),
    }
}

#[test]
fn a_warning_says_how_much_is_left_what_takes_the_space_and_what_can_be_freed() {
    let (level, text) = alert_for(
        &StorageConfig::default(),
        &volume(&["archive", "backups"], 100 * GIB, 8 * GIB),
        Level::Warning,
        &sizes(Some(50 * GIB), Some(20 * GIB), Some(GIB)),
        14,
    );
    assert_eq!(level, AlertLevel::Warning);
    assert_eq!(
        text,
        "Мало места на диске: свободно 8,0 % (8,0 ГБ из 100,0 ГБ; порог 10,0 %). \
         На нём: архив, резервные копии. \
         Занимают: архив 50,0 ГБ, резервные копии 20,0 ГБ. \
         Можно освободить: старые резервные копии (хранится 14, число задаёт retention.backups). \
         Архив удаляется только вместе с данными."
    );
}

#[test]
fn a_critical_alert_uses_the_critical_threshold_and_level() {
    let (level, text) = alert_for(
        &StorageConfig::default(),
        &volume(&["exports"], 100 * GIB, 2 * GIB),
        Level::Critical,
        &sizes(None, None, Some(3 * GIB)),
        14,
    );
    assert_eq!(level, AlertLevel::Critical);
    assert!(text.starts_with(
        "Почти нет места на диске: свободно 2,0 % (2,0 ГБ из 100,0 ГБ; порог 5,0 %)."
    ));
    assert!(text.contains("Занимают: выгрузки 3,0 ГБ."), "{text}");
    assert!(text.contains("Можно освободить: выгрузки."), "{text}");
    assert!(!text.contains("резервные копии"), "{text}");
}

#[test]
fn only_the_folders_on_the_volume_are_named_as_taking_space() {
    let (_, text) = alert_for(
        &StorageConfig::default(),
        &volume(&["backups", "config"], 100 * GIB, 4 * GIB),
        Level::Critical,
        &sizes(Some(90 * GIB), Some(5 * GIB), Some(GIB)),
        7,
    );
    assert!(text.contains("Занимают: резервные копии 5,0 ГБ."), "{text}");
    assert!(!text.contains("архив 90"), "{text}");
    assert!(
        text.contains("На нём: резервные копии, настройки."),
        "{text}"
    );
    assert!(text.contains("хранится 7"), "{text}");
}

#[test]
fn sizes_not_yet_measured_are_said_so() {
    let (_, text) = alert_for(
        &StorageConfig::default(),
        &volume(&["archive"], 100 * GIB, 8 * GIB),
        Level::Warning,
        &Sizes::default(),
        14,
    );
    assert!(
        text.contains("Размеры папок ещё не измерены (измеряются раз в сутки)."),
        "{text}"
    );
    assert!(!text.contains("Занимают"), "{text}");
}

#[test]
fn a_volume_with_nothing_to_free_says_to_move_data_elsewhere() {
    let (_, text) = alert_for(
        &StorageConfig::default(),
        &volume(&["models", "session"], 100 * GIB, 8 * GIB),
        Level::Warning,
        &sizes(Some(GIB), Some(GIB), Some(GIB)),
        14,
    );
    assert!(
        text.contains("Освободить здесь нечего: перенесите данные на другой диск."),
        "{text}"
    );
    assert!(text.contains("На нём: модели, сессия Telegram."), "{text}");
    assert!(!text.contains("Можно освободить"), "{text}");
}

#[test]
fn the_thresholds_named_in_the_text_are_the_configured_ones() {
    let config = StorageConfig {
        warn_free_percent: 20.0,
        critical_free_percent: 8.0,
    };
    let held = volume(&["archive"], 100 * GIB, 15 * GIB);
    let (_, warning) = alert_for(&config, &held, Level::Warning, &Sizes::default(), 14);
    assert!(warning.contains("порог 20,0 %"), "{warning}");
    let (_, critical) = alert_for(&config, &held, Level::Critical, &Sizes::default(), 14);
    assert!(critical.contains("порог 8,0 %"), "{critical}");
}

#[test]
fn every_folder_has_a_name_the_owner_reads_and_an_unknown_one_is_kept_as_it_is() {
    for (role, expected) in [
        ("archive", "архив"),
        ("backups", "резервные копии"),
        ("config", "настройки"),
        ("exports", "выгрузки"),
        ("models", "модели"),
        ("session", "сессия Telegram"),
        ("cache", "cache"),
    ] {
        assert_eq!(role_ru(role), expected, "{role}");
    }
    for (role, _) in volumes::folders(&server_common::env::DataPaths::from_env()) {
        assert_ne!(role_ru(role), role, "{role} has no Russian name");
    }
}

#[test]
fn an_alert_text_carries_no_path_and_no_chat() {
    let (_, text) = alert_for(
        &StorageConfig::default(),
        &volume(&["archive", "backups", "exports"], 100 * GIB, GIB),
        Level::Critical,
        &sizes(Some(10 * GIB), Some(10 * GIB), Some(GIB)),
        14,
    );
    assert!(!text.contains('/') && !text.contains('\\'), "{text}");
}

#[test]
fn the_watch_runs_every_ten_minutes_and_its_memory_has_a_fixed_key() {
    assert_eq!(EVERY, Duration::from_secs(600));
    assert_eq!(STATE_KEY, "disk_watch.state");
}
