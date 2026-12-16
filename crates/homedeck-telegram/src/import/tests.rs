use super::*;

const CONFIG: &str = r#"
[telegram]
api_id = 4242
api_hash = "0123456789abcdef0123456789abcdef"
flood_sleep_threshold = 60

[output]
root_dir = ""
include_sender_names = false
include_raw = true
max_chunk_mb = 10

[recheck]
days = 3
pause_between_chats_sec = 2

[disk]
low_watermark_gb = 20
high_watermark_gb = 25

[backfill]
use_takeout = true
batch_size = "many"

[merged]
enabled = true

[search]
enabled = true

[gui]
theme = "dark"
"#;

struct Fixture {
    _home: tempfile::TempDir,
    source: PathBuf,
    homedeck_library: PathBuf,
}

fn fixture(config: &str) -> Fixture {
    let home = tempfile::tempdir().expect("home");
    let source = home.path().join("ChatImport");
    std::fs::create_dir_all(&source).expect("mkdir");
    std::fs::write(source.join(CONFIG_FILE), config).expect("config");
    std::fs::write(
        source.join(LIBRARY_FILE),
        "[[chat]]\nref = \"@bancosuy\"\nname = \"Bancos\"\n\n[[chat]]\nref = \"-1001234567890\"\n",
    )
    .expect("library");
    let homedeck_library = home.path().join("homedeck").join("chats.toml");
    Fixture {
        _home: home,
        source,
        homedeck_library,
    }
}

fn plan(fixture: &Fixture) -> ImportPlan {
    plan_import(
        &fixture.source,
        &TelegramSettings::default(),
        &fixture.homedeck_library,
    )
    .expect("a plan")
}

fn skipped(plan: &ImportPlan, key: &str) -> Option<String> {
    plan.skipped
        .iter()
        .find(|skip| skip.key == key)
        .map(|skip| skip.reason.clone())
}

#[test]
fn every_setting_of_the_same_name_is_taken_over() {
    let plan = plan(&fixture(CONFIG));
    assert_eq!(plan.settings.telegram.api_id, 4242);
    assert_eq!(plan.settings.telegram.flood_sleep_threshold, 60);
    assert!(!plan.settings.output.include_sender_names);
    assert_eq!(plan.settings.output.max_chunk_mb, 10);
    assert_eq!(plan.settings.recheck.days, 3);
    assert!((plan.settings.recheck.pause_between_chats_sec - 2.0).abs() < f64::EPSILON);
    assert_eq!(
        (
            plan.settings.disk.low_watermark_gb,
            plan.settings.disk.high_watermark_gb
        ),
        (20, 25),
        "watermarks are validated together, not one at a time"
    );
    assert!(plan.imported.contains(&"telegram.api_id".to_string()));
    assert!(!plan.settings.collector.enabled);
}

#[test]
fn what_homedeck_does_not_use_is_listed_with_a_reason() {
    let plan = plan(&fixture(CONFIG));
    for key in [
        "output.include_raw",
        "backfill.use_takeout",
        "merged",
        "search",
        "gui",
        "output.root_dir",
    ] {
        assert!(skipped(&plan, key).is_some(), "{key} was not listed");
    }
    assert_eq!(
        skipped(&plan, "backfill.batch_size").as_deref(),
        Some("the value has the wrong type")
    );
    assert_eq!(plan.settings.backfill.batch_size, 100);
}

#[test]
fn the_api_hash_is_held_as_a_secret_and_never_shown() {
    let plan = plan(&fixture(CONFIG));
    let hash = plan.api_hash.as_ref().expect("the hash");
    assert_eq!(hash.expose(), "0123456789abcdef0123456789abcdef");
    let shown = format!("{plan:?}");
    assert!(!shown.contains("0123456789abcdef"), "{shown}");
}

#[test]
fn an_archive_folder_is_taken_only_when_it_holds_chats() {
    let fixture = fixture(CONFIG);
    let base = fixture.source.parent().expect("parent").join("Desktop");
    let root = base.join("ChatImport");
    let chat = root.join("bancos_-1001");
    std::fs::create_dir_all(&chat).expect("mkdir");
    homedeck_chats::state::save_state(
        &chat,
        &homedeck_chats::ChatState::new(-1001, "Bancos", None, homedeck_chats::UtcSeconds(1)),
    )
    .expect("state");
    let config = CONFIG.replace(
        "root_dir = \"\"",
        &format!("root_dir = {:?}", base.display().to_string()),
    );
    std::fs::write(fixture.source.join(CONFIG_FILE), config).expect("config");
    let plan = plan(&fixture);
    assert_eq!(plan.archive_root.as_deref(), Some(root.as_path()));
}

#[test]
fn the_library_is_copied_only_when_homedeck_has_none() {
    let fixture = fixture(CONFIG);
    let found = plan(&fixture).library.expect("the library");
    assert_eq!(found.entries, 2);
    assert!(!found.kept_existing);
    std::fs::create_dir_all(fixture.homedeck_library.parent().expect("parent")).expect("mkdir");
    std::fs::write(&fixture.homedeck_library, "[[chat]]\nref = \"@mine\"\n").expect("mine");
    assert!(plan(&fixture).library.expect("the library").kept_existing);
}

#[test]
fn applying_writes_the_settings_the_library_and_nothing_else() {
    let fixture = fixture(CONFIG);
    let home = tempfile::tempdir().expect("app home");
    let paths = AppPaths::for_root(home.path());
    let mut plan = plan_import(
        &fixture.source,
        &TelegramSettings::default(),
        &crate::paths::library_path(&paths),
    )
    .expect("a plan");
    plan.api_hash = None;
    let outcome = apply_import(&paths, &plan).expect("applied");
    assert!(outcome.settings_saved && outcome.library_copied);
    assert!(!outcome.api_hash_stored && !outcome.archive_root_set);
    assert_eq!(settings::load(&paths).telegram.api_id, 4242);
    let library = load_library(&crate::paths::library_path(&paths)).expect("copied");
    assert_eq!(library.entries.len(), 2);
    assert!(!crate::paths::session_path(&paths).exists());
}

#[test]
fn a_config_that_is_not_toml_is_refused_without_quoting_it() {
    let fixture = fixture("[telegram\napi_hash = \"secret-value\"");
    let error = plan_import(
        &fixture.source,
        &TelegramSettings::default(),
        &fixture.homedeck_library,
    )
    .expect_err("broken");
    assert!(!error.to_string().contains("secret-value"), "{error}");
}

#[test]
fn a_root_is_expanded_and_named_after_chatimport_as_python_does() {
    assert_eq!(
        chatimport_root("/data/ChatImport"),
        Some(PathBuf::from("/data/ChatImport"))
    );
    assert_eq!(
        chatimport_root("/data/archive"),
        Some(PathBuf::from("/data/archive").join("ChatImport"))
    );
    assert_eq!(chatimport_root("  "), None);
    let references = variable_references("$HOME/a/${XDG_DATA}/%APPDATA%/50%/$");
    let names: Vec<&str> = references.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(names, ["HOME", "XDG_DATA", "APPDATA"]);
}
