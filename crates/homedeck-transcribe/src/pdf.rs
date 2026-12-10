use std::path::Path;
use std::time::{Duration, Instant};

use homedeck_core::CancellationToken;

use crate::process::{CommandSpec, Launcher};

const PRINT_TIMEOUT: Duration = Duration::from_secs(900);
const LATE_FILE_WAIT: Duration = Duration::from_secs(120);
const LATE_FILE_POLL: Duration = Duration::from_millis(200);

pub(crate) enum PdfFailure {
    Cancelled,
    Failed(String),
}

/// `file:///…` for a local path, with everything outside the unreserved set escaped.
pub(crate) fn file_uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut uri = String::from("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                uri.push(byte as char);
            }
            other => uri.push_str(&format!("%{other:02X}")),
        }
    }
    uri
}

pub(crate) fn print_arguments(work: &Path, result: &Path, page: &Path) -> Vec<String> {
    vec![
        "--headless".to_string(),
        "--disable-gpu".to_string(),
        "--no-pdf-header-footer".to_string(),
        "--no-first-run".to_string(),
        format!("--user-data-dir={}", work.join("browser-profile").display()),
        format!("--print-to-pdf={}", result.display()),
        file_uri(page),
    ]
}

/// Prints `html` to `target` through a headless browser with a throwaway profile inside
/// `work`, so the person's own profile is untouched. `on_start` receives the browser's pid.
pub(crate) fn print_pdf(
    launcher: &dyn Launcher,
    browser: &Path,
    html: &str,
    work: &Path,
    target: &Path,
    cancel: &CancellationToken,
    on_start: &mut dyn FnMut(u32),
) -> Result<(), PdfFailure> {
    let page = work.join("transcript.html");
    let result = work.join("transcript.pdf");
    std::fs::write(&page, html).map_err(|error| PdfFailure::Failed(error.to_string()))?;
    let spec = CommandSpec::new(browser, print_arguments(work, &result, &page))
        .with_timeout(PRINT_TIMEOUT);
    let outcome = launcher
        .run(&spec, cancel, on_start, &mut |_| {})
        .map_err(|error| PdfFailure::Failed(format!("cannot start the browser: {error}")))?;
    if outcome.cancelled {
        return Err(PdfFailure::Cancelled);
    }
    if outcome.timed_out {
        return Err(PdfFailure::Failed("the browser timed out".to_string()));
    }
    if !outcome.succeeded() {
        return Err(PdfFailure::Failed(format!(
            "the browser exited with code {:?}",
            outcome.code
        )));
    }
    wait_for_file(&result, cancel)?;
    std::fs::copy(&result, target)
        .map(|_| ())
        .map_err(|error| PdfFailure::Failed(format!("cannot save the PDF: {error}")))
}

/// Edge's launcher can exit before the PDF exists, because the printing goes on in a
/// process it handed the work to; so the file is waited for until it is there and has
/// stopped growing.
fn wait_for_file(path: &Path, cancel: &CancellationToken) -> Result<(), PdfFailure> {
    let started = Instant::now();
    let mut last_size = None;
    loop {
        if cancel.is_cancelled() {
            return Err(PdfFailure::Cancelled);
        }
        let size = std::fs::metadata(path).ok().map(|metadata| metadata.len());
        if size.is_some_and(|size| size > 0) && size == last_size {
            return Ok(());
        }
        if started.elapsed() > LATE_FILE_WAIT {
            return Err(PdfFailure::Failed("the browser wrote no PDF".to_string()));
        }
        last_size = size;
        std::thread::sleep(LATE_FILE_POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeLauncher;

    #[test]
    fn uris_escape_spaces_and_non_ascii_and_keep_drive_letters() {
        assert_eq!(
            file_uri(Path::new("/a b/ü.html")),
            "file:///a%20b/%C3%BC.html"
        );
        assert_eq!(
            file_uri(Path::new("C:\\tools\\work\\t.html")),
            "file:///C:/tools/work/t.html"
        );
    }

    #[test]
    fn the_browser_command_is_the_standalone_tools() {
        let args = print_arguments(
            Path::new("/w"),
            Path::new("/w/t.pdf"),
            Path::new("/w/t.html"),
        );
        assert_eq!(
            &args[..4],
            [
                "--headless",
                "--disable-gpu",
                "--no-pdf-header-footer",
                "--no-first-run"
            ]
        );
        assert!(args[4].starts_with("--user-data-dir="));
        assert!(args[5].starts_with("--print-to-pdf="));
        assert_eq!(args[6], "file:///w/t.html");
    }

    #[test]
    fn a_printed_pdf_is_copied_and_a_failing_browser_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out.pdf");
        let launcher = FakeLauncher::default();
        let cancel = CancellationToken::new();
        let done = print_pdf(
            &launcher,
            Path::new("browser"),
            "<p>",
            dir.path(),
            &target,
            &cancel,
            &mut |_| {},
        );
        assert!(done.is_ok());
        assert!(target.is_file());

        let failing = FakeLauncher {
            browser_exit: 1,
            ..FakeLauncher::default()
        };
        let other = dir.path().join("other.pdf");
        let result = print_pdf(
            &failing,
            Path::new("browser"),
            "<p>",
            dir.path(),
            &other,
            &cancel,
            &mut |_| {},
        );
        assert!(matches!(result, Err(PdfFailure::Failed(_))));
        assert!(!other.exists());
    }
}

#[cfg(test)]
mod extra_tests;
