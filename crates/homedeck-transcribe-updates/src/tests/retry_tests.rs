use std::io::Cursor;
use std::sync::Mutex;

use homedeck_core::CancellationToken;

use crate::UpdateError;
use crate::download::{DownloadSpec, download_verified};
use crate::net::{Download, Fetcher, get_text};
use crate::testing::sha_of;

/// Drops the connection a set number of times before answering, the way Hugging Face
/// sometimes does; a download is cut after `cut_at` bytes on each dropped attempt.
struct Flaky {
    drops: Mutex<u32>,
    body: Vec<u8>,
    cut_at: usize,
    ranges: Mutex<Vec<u64>>,
}

impl Flaky {
    fn new(drops: u32, body: &[u8], cut_at: usize) -> Self {
        Self {
            drops: Mutex::new(drops),
            body: body.to_vec(),
            cut_at,
            ranges: Mutex::new(Vec::new()),
        }
    }

    fn drop_now(&self) -> bool {
        let mut drops = self.drops.lock().unwrap();
        if *drops == 0 {
            return false;
        }
        *drops -= 1;
        true
    }
}

impl Fetcher for Flaky {
    fn get_text(&self, url: &str) -> Result<String, UpdateError> {
        if self.drop_now() {
            return Err(UpdateError::Network {
                url: url.to_string(),
                reason: "An existing connection was forcibly closed by the remote host."
                    .to_string(),
            });
        }
        Ok(String::from_utf8(self.body.clone()).unwrap())
    }

    fn open_download(&self, _url: &str, range_from: u64) -> Result<Download, UpdateError> {
        self.ranges.lock().unwrap().push(range_from);
        let start = range_from as usize;
        let rest = self.body[start..].to_vec();
        let length = rest.len() as u64;
        let served = if self.drop_now() {
            rest[..self.cut_at.min(rest.len())].to_vec()
        } else {
            rest
        };
        Ok(Download {
            status: if range_from > 0 { 206 } else { 200 },
            content_length: Some(length),
            range_start: (range_from > 0).then_some(range_from),
            reader: Box::new(Cursor::new(served)),
        })
    }
}

#[test]
fn a_dropped_metadata_request_is_tried_again() {
    let flaky = Flaky::new(3, b"{}", 0);
    assert_eq!(
        get_text(&flaky, "https://huggingface.co/api/models/a/b").unwrap(),
        "{}"
    );
}

#[test]
fn a_source_that_keeps_dropping_is_reported_after_a_few_attempts() {
    let flaky = Flaky::new(10, b"{}", 0);
    let error = get_text(&flaky, "https://huggingface.co/api/models/a/b").unwrap_err();
    assert!(matches!(error, UpdateError::Network { .. }), "{error}");
    assert_eq!(*flaky.drops.lock().unwrap(), 6, "four attempts, no more");
}

#[test]
fn a_refused_host_is_not_retried() {
    let flaky = Flaky::new(1, b"{}", 0);
    let error = get_text(&flaky, "https://example.com/x").unwrap_err();
    assert!(matches!(error, UpdateError::HostNotAllowed { .. }));
    assert_eq!(*flaky.drops.lock().unwrap(), 1);
}

#[test]
fn a_download_cut_twice_resumes_from_where_it_stopped_and_verifies() {
    let body: Vec<u8> = (0..10_000u32).map(|n| (n % 251) as u8).collect();
    let flaky = Flaky::new(2, &body, 3_000);
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("model.gguf.part");
    let expected = sha_of(&body);
    let spec = DownloadSpec {
        item: "model",
        url: "https://huggingface.co/a/b/resolve/c/model.gguf",
        part: &part,
        expected_sha256: &expected,
        expected_size: Some(body.len() as u64),
    };

    download_verified(&flaky, &spec, &CancellationToken::new(), &mut |_, _| {}).unwrap();

    assert_eq!(std::fs::read(&part).unwrap(), body);
    assert_eq!(*flaky.ranges.lock().unwrap(), [0, 3_000, 6_000]);
}

#[test]
fn a_cancel_during_the_pause_between_attempts_stops_the_download() {
    let body = vec![7u8; 4_000];
    let flaky = Flaky::new(10, &body, 1_000);
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("file.part");
    let expected = sha_of(&body);
    let spec = DownloadSpec {
        item: "file",
        url: "https://huggingface.co/a/b/resolve/c/file.bin",
        part: &part,
        expected_sha256: &expected,
        expected_size: Some(body.len() as u64),
    };
    let cancel = CancellationToken::new();
    let error = download_verified(&flaky, &spec, &cancel, &mut |done, _| {
        if done >= 1_000 {
            cancel.cancel();
        }
    })
    .unwrap_err();
    assert!(matches!(error, UpdateError::Cancelled), "{error}");
    assert!(part.is_file(), "the part stays for a later resume");
}
