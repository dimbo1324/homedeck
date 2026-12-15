//! The system tray: show the window, pause or resume collection, or quit; and whether
//! closing the window hides it.
//!
//! The collector keeps running while the window is hidden into the tray, so the tray is
//! also where the person stops it without reopening the window. The tooltip says what the
//! collector is doing, in the interface language the settings held at startup.

use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::Manager;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;

use homedeck_core::config;
use homedeck_telegram::ServiceCommand;

use crate::state::AppState;

/// How often the tooltip is offered a fresh collector state.
const TOOLTIP_EVERY: Duration = Duration::from_secs(3);

/// Brings the already-running instance's window back to the user.
///
/// Shared by the single-instance callback and the tray's "Show" item, because "the user
/// asked for this application" has exactly one correct answer regardless of how they
/// asked. All three calls are needed and in this order: a window can be hidden, minimised,
/// *and* behind another window at the same time, and skipping any one of them produces the
/// bug where clicking the shortcut appears to do nothing.
///
/// Every result is discarded on purpose — each of these fails only if the window has
/// already been destroyed, in which case there is nothing left to raise and nothing
/// useful to report.
pub(crate) fn raise_existing_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// What closing the main window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseAction {
    /// The window is hidden; the process and its tray icon keep running.
    HideToTray,
    /// The window is destroyed and, being the last one, the application exits.
    Exit,
}

/// The one place that decides what closing the window means.
///
/// Hiding is only safe while something on screen can bring the window back, and that is
/// the tray icon alone. Where the tray failed to build — a headless container, GNOME
/// without the AppIndicator extension, `ssh -X`, hosts [`install_tray`] already treats as
/// normal — a hidden window would be unreachable, so the answer there is the old one:
/// close means exit.
pub(crate) fn close_action(tray_active: bool) -> CloseAction {
    if tray_active {
        CloseAction::HideToTray
    } else {
        CloseAction::Exit
    }
}

/// Reacts to the main window's close request, hiding it instead when the tray can restore it.
pub(crate) fn on_close_requested(window: &tauri::Window, api: &tauri::CloseRequestApi) {
    if window.label() != "main" {
        return;
    }
    let tray_active = window
        .state::<AppState>()
        .tray_active
        .load(Ordering::SeqCst);
    if close_action(tray_active) == CloseAction::HideToTray {
        api.prevent_close();
        // A failed hide leaves the window up, which is the harmless outcome; the close
        // request stays refused so the process does not vanish from under its tray icon.
        let _ = window.hide();
    }
}

/// Really quits: undoes what homedeck did to other processes, then exits.
///
/// Shared by the tray's Quit and the consent screen's Quit. Before asking to exit:
/// `app.exit` does not unwind the background threads, an export killed mid-archive would
/// leave its staging directory behind, and a paused process would stay paused. With the
/// window merely hidden nothing else would run this, so it is not left to the window's
/// destruction.
pub(crate) fn quit(app: &tauri::AppHandle) {
    crate::shutdown::release(&app.state::<AppState>());
    app.exit(0);
}

/// The four menu captions, in the interface language the settings file holds.
fn menu_labels(language: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    match language {
        "ru" => (
            "Показать homedeck",
            "Приостановить сбор",
            "Продолжить сбор",
            "Выйти",
        ),
        _ => (
            "Show homedeck",
            "Pause collection",
            "Resume collection",
            "Quit",
        ),
    }
}

/// What the tray says the collector is doing. `state` is the engine's own word; `chats` is
/// how many chats it collects, named only while it collects.
fn tooltip(language: &str, state: &str, chats: usize) -> String {
    let collecting = state == "running" || state == "starting";
    let paused = state == "paused";
    let needs_sign_in = state == "need_login" || state == "not_configured";
    match (language, collecting, paused, needs_sign_in) {
        ("ru", true, _, _) => format!("homedeck — идёт сбор, чатов: {chats}"),
        ("ru", _, true, _) => "homedeck — сбор на паузе".to_string(),
        ("ru", _, _, true) => "homedeck — нужен вход в Telegram".to_string(),
        ("ru", _, _, _) => "homedeck — сбор выключен".to_string(),
        (_, true, _, _) => format!("homedeck — collecting {chats} chat(s)"),
        (_, _, true, _) => "homedeck — collection paused".to_string(),
        (_, _, _, true) => "homedeck — Telegram sign-in needed".to_string(),
        (_, _, _, _) => "homedeck — collection off".to_string(),
    }
}

/// Runs pause or resume off the window's thread: the engine can wait on the network.
fn send(app: &tauri::AppHandle, command: ServiceCommand) {
    let host = app.state::<AppState>().telegram.clone();
    let _ = std::thread::Builder::new()
        .name("telegram-tray".to_string())
        .spawn(move || {
            let _ = host.command(command);
        });
}

/// Keeps the tooltip and the two collection items in step with the collector: pause is
/// offered only while it collects, resume only while it is paused. Ends when the tray icon
/// is gone.
fn watch_collector(
    app: tauri::AppHandle,
    language: String,
    pause: MenuItem<tauri::Wry>,
    resume: MenuItem<tauri::Wry>,
) {
    let host = app.state::<AppState>().telegram.clone();
    let _ = std::thread::Builder::new()
        .name("telegram-tray-state".to_string())
        .spawn(move || {
            let mut last = String::new();
            loop {
                let status = host.status();
                let text = tooltip(&language, &status.state, status.chats.len());
                if text != last {
                    let Some(tray) = app.tray_by_id("main") else {
                        return;
                    };
                    let _ = tray.set_tooltip(Some(text.as_str()));
                    let _ = pause.set_enabled(status.state == "running");
                    let _ = resume.set_enabled(status.state == "paused");
                    last = text;
                }
                std::thread::sleep(TOOLTIP_EVERY);
            }
        });
}

/// Builds the tray icon and its menu, and records that the window may now hide into it.
///
/// Deliberately minimal. Legacy's tray offered a "quick export" that ran with whatever
/// settings happened to be saved — a one-click way to write a bundle without seeing the
/// preview, from a product whose entire purpose is looking before you share. Showing the
/// window is the honest version of that shortcut; pausing or resuming collection is the
/// one thing the collector genuinely needs to be reachable without a window.
///
/// Closing the window hides it while this succeeded ([`close_action`]); the tray's
/// "Show homedeck" (or launching the application again, which the single-instance handler
/// answers with [`raise_existing_window`]) brings it back, and "Quit" ends the process.
/// Building can fail — see the `eprintln!` around the call in [`crate::run`] (audit
/// 2026-09-07, L-5) — and then `tray_active` stays false, so a close still exits instead
/// of stranding a hidden window.
///
/// The captions follow `language` in the settings file as it is at startup; switching the
/// language in the interface later does not rebuild the menu until the next launch.
/// No first-hide notice is shown: the application has no notification mechanism usable
/// without its window.
pub(crate) fn install_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    let language = homedeck_core::AppPaths::resolve()
        .map(|paths| config::load(&paths).normalized_language().to_string())
        .unwrap_or_default();
    let (show_label, pause_label, resume_label, quit_label) = menu_labels(&language);
    let show = MenuItem::with_id(app, "show", show_label, true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", pause_label, false, None::<&str>)?;
    let resume = MenuItem::with_id(app, "resume", resume_label, false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", quit_label, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &pause, &resume, &quit])?;

    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().ok_or_else(|| {
            tauri::Error::AssetNotFound("the bundled window icon is missing".to_string())
        })?)
        .tooltip(tooltip(&language, "stopped", 0))
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => raise_existing_window(app),
            "pause" => send(app, ServiceCommand::Pause { chat: None }),
            "resume" => send(app, ServiceCommand::Resume { chat: None }),
            "quit" => self::quit(app),
            _ => {}
        })
        .build(app)?;
    app.state::<AppState>()
        .tray_active
        .store(true, Ordering::SeqCst);
    watch_collector(app.clone(), language, pause, resume);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_hides_the_window_only_while_a_tray_icon_can_bring_it_back() {
        assert_eq!(close_action(true), CloseAction::HideToTray);
        assert_eq!(close_action(false), CloseAction::Exit);
    }

    #[test]
    fn the_menu_follows_the_interface_language_and_defaults_to_english() {
        assert_eq!(
            menu_labels("ru"),
            (
                "Показать homedeck",
                "Приостановить сбор",
                "Продолжить сбор",
                "Выйти"
            )
        );
        assert_eq!(
            menu_labels("en"),
            (
                "Show homedeck",
                "Pause collection",
                "Resume collection",
                "Quit"
            )
        );
        assert_eq!(menu_labels(""), menu_labels("en"));
    }

    #[test]
    fn the_tooltip_names_what_the_collector_is_doing() {
        assert_eq!(
            tooltip("en", "running", 8),
            "homedeck — collecting 8 chat(s)"
        );
        assert_eq!(tooltip("en", "paused", 8), "homedeck — collection paused");
        assert_eq!(
            tooltip("en", "need_login", 0),
            "homedeck — Telegram sign-in needed"
        );
        assert_eq!(tooltip("en", "stopped", 0), "homedeck — collection off");
        assert_eq!(
            tooltip("ru", "running", 3),
            "homedeck — идёт сбор, чатов: 3"
        );
        assert_eq!(tooltip("ru", "paused", 3), "homedeck — сбор на паузе");
        assert_eq!(
            tooltip("ru", "not_configured", 0),
            "homedeck — нужен вход в Telegram"
        );
        assert_eq!(tooltip("ru", "stopped", 0), "homedeck — сбор выключен");
    }
}
