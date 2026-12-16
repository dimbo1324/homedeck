//! The homedeck desktop shell.
//!
//! ## What this crate is, and is not
//!
//! It is a **front end**, the second one after `homedeck-cli`. Every decision about what
//! an export means — which files, which safe mode, what a preset sets — lives in the
//! domain crates and is reached through `homedeck-engine`. This crate resolves inputs,
//! calls that, and shapes the answer for a webview. When the GUI and the CLI are asked
//! the same question they run the same code, which is the only way they stay honest with
//! each other.
//!
//! It is deliberately *not* built on top of `homedeck-cli`: BLUEPRINT §C.2 puts the
//! Tauri shell and the CLI side by side over the engine, not in a chain. Shelling out to
//! a binary to render a tree would mean parsing text this process could have had as a
//! struct, and would make the GUI depend on the CLI's output format staying stable.
//!
//! ## The isolation boundary
//!
//! The webview is granted no filesystem permission at all
//! (`capabilities/default.json`). It cannot read a file, list a directory, or spawn a
//! process. Everything it needs happens in a `#[tauri::command]` here, and the two
//! places the *user* reaches the filesystem — picking a folder, opening a result — go
//! through the OS's own dialog and handler via the `dialog`/`opener` plugins. That is
//! ROADMAP §3's isolation requirement enforced by capability rather than by convention.
//!
//! The content-security policy in `tauri.conf.json` carries the same idea for the
//! network: it lists no remote origin, so invariant I1 ("analysis is local, always")
//! holds even if a future page tried to `fetch` something.
//!
//! ## One process per machine
//!
//! The application is single-instance. Launching it again does not start a second process:
//! the new one exits immediately and hands the activation to the running one, which raises
//! its window. This is not cosmetic — a second instance would build a second tray icon
//! (cluttering the notification area with duplicates of the same app) and open a second
//! connection to the same SQLite history database.
//!
//! ## Closing the window
//!
//! While the tray icon exists, closing the window only hides it: the process keeps running
//! and the tray's "Show homedeck" (or a second launch) brings the window back. Without a
//! tray, closing exits as before. Only the tray's Quit (or the consent screen's, through
//! `quit_app`) ends a running tray session; see [`tray`].

pub mod commands;
pub mod dto;
pub mod error;
pub mod shutdown;
#[cfg(unix)]
mod signals;
pub mod state;
mod tray;
pub mod tree;
mod window_fit;

use tauri::{Manager, RunEvent, Runtime};

use state::AppState;

/// Builds and runs the application.
///
/// Split out of `main` so the binary is a one-liner and this stays testable as a
/// library — the command functions are unit-tested directly, without a webview.
pub fn run() {
    // Before anything else: `strip = "symbols"` in release builds and
    // `windows_subsystem = "windows"` hiding the console on Windows mean a release panic
    // is otherwise completely silent (audit 2026-09-07, G-1). Best-effort, matching
    // `commands::open_log_sink` — a missing home directory must not stop the app from
    // starting, only leave this one diagnostic path unavailable.
    if let Ok(app_paths) = homedeck_core::AppPaths::resolve() {
        homedeck_engine::install_panic_hook(app_paths.log_dir());
        // Audit 2026-09-07, S-9: the extracted-bundle cache gets the same "clean up once
        // at startup" treatment as the panic hook's own directory resolution — a fixed,
        // reproducible cache, not user data, so a sweep failure here must not stop the
        // application any more than a missing log directory would.
        commands::export::migrate_and_sweep_extraction_cache(&app_paths);
    }

    tauri::Builder::default()
        // Registered first, as the plugin requires: it has to claim the single-instance
        // lock before anything else in this process starts allocating windows or tray
        // icons, because a second launch must be turned away before it builds any of that.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::raise_existing_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .setup(|app| {
            // The tray is a convenience, not a condition of running (audit 2026-09-07,
            // L-5): on Windows it is always available, but on Linux it is a
            // StatusNotifierItem over D-Bus (`libayatana-appindicator3`), and there is
            // no host to register it with at all on plain GNOME, in a headless
            // container, or over `ssh -X`. Propagating a build failure here with `?`
            // used to abort `setup` entirely — a decorative feature turned into a hard
            // launch dependency, with no window, no message, and nothing to diagnose it
            // by. `eprintln!` rather than a real log sink: until G-1 gives this crate
            // somewhere to write, stderr is what "not yet dropped on the floor" means.
            if let Err(error) = tray::install_tray(app.handle()) {
                eprintln!("homedeck: tray icon was not created: {error}");
            }

            // A configured window size is an intent, not a measurement of the screen it
            // opens on: 1100x760 does not fit a 1280x752 work area, which is what 150%
            // scaling on a 1920x1200 panel produces. Best-effort — a window at the
            // configured size is a nuisance, and refusing to start over one would be
            // worse.
            let _ = window_fit::fit_main_window(app.handle());

            // Whatever a run that never got to clean up left paused is resumed here,
            // off the thread that shows the window: it lists every process.
            let processes = app.state::<AppState>().processes.clone();
            let recovery = std::thread::Builder::new()
                .name("process-recovery".to_string())
                .spawn(move || {
                    // Each outcome is in the activity log; nothing here can act on one.
                    let _still_suspended = processes.recover_after_restart();
                });
            if let Err(error) = recovery {
                eprintln!("homedeck: paused processes were not looked for: {error}");
            }

            #[cfg(unix)]
            if let Err(error) = signals::install(app.handle()) {
                eprintln!("homedeck: SIGTERM, SIGINT and SIGHUP are not handled: {error}");
            }

            // Resume collection when it was on. Off the thread that shows the window:
            // starting the engine takes the archive lock and connects to Telegram, and a
            // slow or failing connection must not delay the first paint.
            let telegram_host = app.state::<AppState>().telegram.clone();
            let telegram_app = app.handle().clone();
            let telegram_start = std::thread::Builder::new()
                .name("telegram-autostart".to_string())
                .spawn(move || {
                    let Ok(paths) = homedeck_core::AppPaths::resolve() else {
                        return;
                    };
                    if !homedeck_telegram::settings::load(&paths).collector.enabled {
                        return;
                    }
                    if let Err(error) = commands::telegram::control::ensure_started(
                        &telegram_app,
                        &telegram_host,
                        &paths,
                    ) {
                        eprintln!("homedeck: the Telegram collector was not started: {error}");
                    }
                });
            if let Err(error) = telegram_start {
                eprintln!("homedeck: collection was not resumed: {error}");
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => tray::on_close_requested(window, api),
            tauri::WindowEvent::Destroyed => shutdown::release(&window.state::<AppState>()),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info::get_app_info,
            commands::settings::load_global_settings,
            commands::settings::save_global_settings,
            commands::settings::export_global_settings,
            commands::settings::import_global_settings,
            commands::settings::apply_preset,
            commands::settings::apply_profile,
            commands::project::open_project,
            commands::project::preview_project,
            commands::project::scan_project,
            commands::project::explain_file,
            commands::export::start_export,
            commands::export::cancel_export,
            commands::export::reports::read_project_profile,
            commands::export::reports::open_dashboard,
            commands::export::reports::open_project_overview,
            commands::export::reports::open_onboarding_guide,
            commands::export::reports::open_review_checklist,
            commands::ai::list_local_agents,
            commands::ai::prepare_handoff,
            commands::window::quit_app,
            commands::window::startup_zoom,
            commands::window::monitor_zoom,
            commands::window::save_ui_zoom,
            commands::ai::ai_api_status,
            commands::ai::ai_api_plan,
            commands::ai::ai_api_ask,
            commands::ai::ai_api_store_key,
            commands::ai::ai_api_clear_key,
            commands::sanitize::start_sanitize,
            commands::sanitize::cancel_sanitize,
            commands::single_file::default_single_file_name,
            commands::single_file::plan_single_file,
            commands::single_file::start_single_file_export,
            commands::single_file::copy_single_file,
            commands::single_file::cancel_single_file_export,
            commands::destinations::default_save_dir,
            commands::destinations::archive_capabilities,
            commands::history::fetch_history,
            commands::history::compare_export_runs,
            commands::watch::start_watch,
            commands::watch::stop_watch,
            commands::window::set_ui_zoom,
            commands::system::list_processes,
            commands::system::list_ports,
            commands::system::system_snapshot,
            commands::system::open_local_port,
            commands::process::process_action,
            commands::process::kill_process_tree,
            commands::process::process_is_running,
            commands::process::managed_processes,
            commands::autostart::list_autostart,
            commands::autostart::set_autostart_enabled,
            commands::disk::list_volumes,
            commands::disk::start_disk_scan,
            commands::disk::cancel_disk_scan,
            commands::environment::environment_report,
            commands::inventory::inventory_plan,
            commands::inventory::start_inventory,
            commands::inventory::cancel_inventory,
            commands::telegram::telegram_archive_status,
            commands::telegram::telegram_set_archive,
            commands::telegram::telegram_check,
            commands::telegram::telegram_export_json,
            commands::telegram::link::open_telegram_link,
            commands::telegram::control::telegram_collector_status,
            commands::telegram::control::telegram_load_settings,
            commands::telegram::control::telegram_set_api_id,
            commands::telegram::control::telegram_set_api_hash,
            commands::telegram::control::telegram_clear_api_hash,
            commands::telegram::control::telegram_login_start,
            commands::telegram::control::telegram_login_code,
            commands::telegram::control::telegram_login_password,
            commands::telegram::control::telegram_logout,
            commands::telegram::control::telegram_start_collection,
            commands::telegram::control::telegram_stop_collection,
            commands::telegram::control::telegram_pause_collection,
            commands::telegram::control::telegram_resume_collection,
            commands::telegram::control::telegram_library,
            commands::telegram::control::telegram_library_add,
            commands::telegram::control::telegram_library_set_enabled,
            commands::telegram::control::telegram_library_remove,
            commands::telegram::upkeep::telegram_dialogs,
            commands::telegram::upkeep::telegram_recheck,
            commands::telegram::upkeep::telegram_backfill_deeper,
            commands::telegram::upkeep::telegram_trim_preview,
            commands::telegram::upkeep::telegram_trim,
            commands::telegram::upkeep::telegram_repair,
            commands::telegram::upkeep::telegram_set_media,
            commands::telegram::upkeep::telegram_import_preview,
            commands::telegram::upkeep::telegram_import_apply,
            commands::knowledge::userdata::knowledge_notes,
            commands::knowledge::userdata::knowledge_save_note,
            commands::knowledge::userdata::knowledge_delete_note,
            commands::knowledge::userdata::knowledge_saved_queries,
            commands::knowledge::userdata::knowledge_save_query,
            commands::knowledge::userdata::knowledge_delete_query,
            commands::knowledge::userdata::knowledge_topics,
            commands::knowledge::packs::knowledge_packs,
            commands::knowledge::packs::knowledge_pack_create,
            commands::knowledge::packs::knowledge_pack_move_out,
            commands::knowledge::packs::knowledge_pack_merge_back,
            commands::knowledge::packs::knowledge_pack_export,
            commands::knowledge::packs::knowledge_pack_import,
            commands::knowledge::packs::knowledge_pack_verify,
            commands::knowledge::packs::knowledge_pack_mount,
            commands::knowledge::knowledge_status,
            commands::knowledge::knowledge_search,
            commands::knowledge::knowledge_context,
            commands::knowledge::knowledge_resolve_period,
            commands::knowledge::knowledge_rebuild_index,
            commands::assistant::assistant_status,
            commands::assistant::assistant_load_settings,
            commands::assistant::assistant_presets,
            commands::assistant::assistant_save_settings,
            commands::assistant::assistant_save_profile,
            commands::assistant::assistant_select_profile,
            commands::assistant::assistant_delete_profile,
            commands::assistant::assistant_set_key,
            commands::assistant::assistant_clear_key,
            commands::assistant::assistant_list_models,
            commands::assistant::assistant_send,
            commands::assistant::assistant_cancel,
            commands::assistant::assistant_conversations,
            commands::assistant::assistant_conversation,
            commands::assistant::assistant_rename_conversation,
            commands::assistant::assistant_delete_conversation,
            commands::assistant::assistant_sent_log,
            commands::assistant::assistant_clear_sent_log,
            commands::assistant::assistant_pseudonyms,
            commands::transcribe::transcribe_load_settings,
            commands::transcribe::transcribe_save_settings,
            commands::transcribe::transcribe_status,
            commands::transcribe::transcribe_discover,
            commands::transcribe::transcribe_plan,
            commands::transcribe::run::start_transcription,
            commands::transcribe::run::cancel_transcribe_run,
            commands::transcribe::compare::start_model_comparison,
            commands::transcribe::updates::check_transcribe_updates,
            commands::transcribe::updates::start_transcribe_update,
            commands::transcribe::updates::rollback_transcribe_component,
            commands::transcribe::updates::add_local_transcribe_model,
            commands::transcribe::updates::remove_local_transcribe_model,
        ])
        .build(tauri::generate_context!())
        .expect("the Tauri context is generated at build time and cannot fail to load")
        .run(on_run_event);
}

/// The last word on every exit the event loop sees, whichever route led to it.
fn on_run_event<R: Runtime>(app: &tauri::AppHandle<R>, event: RunEvent) {
    if matches!(event, RunEvent::Exit) {
        shutdown::release(&app.state::<AppState>());
    }
}
