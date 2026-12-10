use super::*;
use crate::process::Outcome;
use crate::testing::{FakeLauncher, ScriptedLauncher};

fn print(
    launcher: &dyn Launcher,
    dir: &Path,
    target: &Path,
    cancel: &CancellationToken,
) -> Result<(), PdfFailure> {
    print_pdf(
        launcher,
        Path::new("browser"),
        "<p>Привет</p>",
        dir,
        target,
        cancel,
        &mut |_| {},
    )
}

fn failure(result: Result<(), PdfFailure>) -> String {
    match result {
        Err(PdfFailure::Failed(detail)) => detail,
        Err(PdfFailure::Cancelled) => "cancelled".to_string(),
        Ok(()) => "ok".to_string(),
    }
}

#[test]
fn reserved_characters_in_a_path_cannot_end_the_uri_early() {
    assert_eq!(
        file_uri(Path::new("/a/b#c?d%e&f=g.html")),
        "file:///a/b%23c%3Fd%25e%26f%3Dg.html"
    );
    assert_eq!(
        file_uri(Path::new("/w/(1) 'x' \"y\".html")),
        "file:///w/%281%29%20%27x%27%20%22y%22.html"
    );
}

#[test]
fn a_cyrillic_path_is_percent_encoded_as_utf8() {
    assert_eq!(
        file_uri(Path::new("/работа/т.html")),
        "file:///%D1%80%D0%B0%D0%B1%D0%BE%D1%82%D0%B0/%D1%82.html"
    );
}

#[test]
fn every_uri_is_ascii_with_the_file_scheme() {
    for path in ["/a b", "C:\\Users\\Иван\\w\\t.html", "relative/t.html", "/"] {
        let uri = file_uri(Path::new(path));
        assert!(uri.starts_with("file:///"), "{uri}");
        assert!(uri.is_ascii(), "{uri}");
        assert!(!uri.contains(' ') && !uri.contains('\\'), "{uri}");
    }
}

#[test]
fn the_browser_gets_a_throwaway_profile_and_prints_inside_the_work_folder() {
    let work = Path::new("/tools/work/run-1");
    let args = print_arguments(
        work,
        &work.join("transcript.pdf"),
        &work.join("transcript.html"),
    );
    let profile = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--user-data-dir="))
        .unwrap();
    assert!(Path::new(profile).starts_with(work));
    let printed = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--print-to-pdf="))
        .unwrap();
    assert!(Path::new(printed).starts_with(work));
    assert!(args.iter().all(|arg| !arg.starts_with("--remote")));
    assert!(args.last().unwrap().starts_with("file:///"));
}

#[test]
fn the_page_is_written_unchanged_and_the_browser_pid_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("out.pdf");
    let mut pids = Vec::new();
    let result = print_pdf(
        &FakeLauncher::default(),
        Path::new("browser"),
        "<p>Привет</p>",
        dir.path(),
        &target,
        &CancellationToken::new(),
        &mut |pid| pids.push(pid),
    );
    assert!(result.is_ok());
    assert_eq!(pids, [7001]);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("transcript.html")).unwrap(),
        "<p>Привет</p>"
    );
    assert_eq!(std::fs::read(&target).unwrap(), b"%PDF-1.4");
}

#[test]
fn a_cancelled_token_stops_the_wait_for_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("out.pdf");
    let cancel = CancellationToken::new();
    cancel.cancel();
    let result = print(&FakeLauncher::default(), dir.path(), &target, &cancel);
    assert!(matches!(result, Err(PdfFailure::Cancelled)));
    assert!(!target.exists());
}

#[test]
fn a_browser_stopped_by_the_cancellation_is_cancelled_not_failed() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = ScriptedLauncher::new(
        &[],
        Outcome {
            code: None,
            cancelled: true,
            timed_out: false,
        },
    );
    let result = print(
        &launcher,
        dir.path(),
        &dir.path().join("o.pdf"),
        &CancellationToken::new(),
    );
    assert!(matches!(result, Err(PdfFailure::Cancelled)));
}

#[test]
fn a_browser_that_times_out_is_a_failure_that_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = ScriptedLauncher::new(
        &[],
        Outcome {
            code: None,
            cancelled: false,
            timed_out: true,
        },
    );
    let result = print(
        &launcher,
        dir.path(),
        &dir.path().join("o.pdf"),
        &CancellationToken::new(),
    );
    assert_eq!(failure(result), "the browser timed out");
}

#[test]
fn a_browser_that_cannot_start_is_a_failure_that_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let result = print(
        &ScriptedLauncher::failing_to_start(),
        dir.path(),
        &dir.path().join("o.pdf"),
        &CancellationToken::new(),
    );
    assert!(failure(result).starts_with("cannot start the browser"));
}

#[test]
fn a_nonzero_exit_names_the_code() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher {
        browser_exit: 3,
        ..FakeLauncher::default()
    };
    let result = print(
        &launcher,
        dir.path(),
        &dir.path().join("o.pdf"),
        &CancellationToken::new(),
    );
    assert_eq!(failure(result), "the browser exited with code Some(3)");
}

#[test]
fn a_target_in_a_missing_folder_is_a_failure_and_no_pdf_appears() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("gone").join("o.pdf");
    let result = print(
        &FakeLauncher::default(),
        dir.path(),
        &target,
        &CancellationToken::new(),
    );
    assert!(failure(result).starts_with("cannot save the PDF"));
    assert!(!target.exists());
}

#[test]
fn a_work_folder_that_cannot_hold_the_page_is_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing");
    let result = print(
        &FakeLauncher::default(),
        &missing,
        &dir.path().join("o.pdf"),
        &CancellationToken::new(),
    );
    assert!(matches!(result, Err(PdfFailure::Failed(_))));
}

#[test]
fn the_launcher_is_asked_once_with_a_long_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = ScriptedLauncher::new(&[], Outcome::default());
    let _ = print(
        &launcher,
        dir.path(),
        &dir.path().join("o.pdf"),
        &CancellationToken::new(),
    );
    assert_eq!(launcher.commands.lock().unwrap().len(), 1);
    assert!(PRINT_TIMEOUT >= Duration::from_secs(600));
}
