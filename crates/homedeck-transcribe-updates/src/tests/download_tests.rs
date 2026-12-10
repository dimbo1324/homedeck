use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Mutex;

use homedeck_core::CancellationToken;

use crate::UpdateError;
use crate::download::{DownloadSpec, download_verified};
use crate::net::{Download, Fetcher};
use crate::testing::sha_of;

const URL: &str = "https://huggingface.co/a/b/resolve/c/model.gguf";

type Answer = Box<dyn Fn(u64) -> Result<Download, UpdateError> + Send + Sync>;

struct Scripted {
    answer: Answer,
    ranges: Mutex<Vec<u64>>,
}

impl Scripted {
    fn new(answer: impl Fn(u64) -> Result<Download, UpdateError> + Send + Sync + 'static) -> Self {
        Self {
            answer: Box::new(answer),
            ranges: Mutex::new(Vec::new()),
        }
    }

    fn requested(&self) -> Vec<u64> {
        self.ranges.lock().unwrap().clone()
    }
}

impl Fetcher for Scripted {
    fn get_text(&self, url: &str) -> Result<String, UpdateError> {
        Err(UpdateError::Network {
            url: url.to_string(),
            reason: "text is not scripted".to_string(),
        })
    }

    fn open_download(&self, _url: &str, range_from: u64) -> Result<Download, UpdateError> {
        self.ranges.lock().unwrap().push(range_from);
        (self.answer)(range_from)
    }
}

fn body(status: u16, bytes: &[u8], range_start: Option<u64>, length: Option<u64>) -> Download {
    Download {
        status,
        content_length: length,
        range_start,
        reader: Box::new(Cursor::new(bytes.to_vec())),
    }
}

struct Failing;

impl Read for Failing {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("connection reset"))
    }
}

fn payload(len: usize) -> Vec<u8> {
    (0..len).map(|n| (n % 241) as u8).collect()
}

fn fetch(
    fetcher: &dyn Fetcher,
    part: &Path,
    expected: &str,
    size: Option<u64>,
) -> Result<(), UpdateError> {
    let spec = DownloadSpec {
        item: "model",
        url: URL,
        part,
        expected_sha256: expected,
        expected_size: size,
    };
    download_verified(fetcher, &spec, &CancellationToken::new(), &mut |_, _| {})
}

fn is_mismatch(result: &Result<(), UpdateError>) -> bool {
    matches!(result, Err(UpdateError::ChecksumMismatch { .. }))
}

#[test]
fn a_wrong_hash_never_leaves_the_part_behind() {
    let good = payload(5_000);
    let served = good.clone();
    let fetcher = Scripted::new(move |_| Ok(body(200, &served, None, Some(5_000))));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("model.gguf.part");

    let result = fetch(&fetcher, &part, &sha_of(b"something else"), Some(5_000));

    assert!(is_mismatch(&result), "{result:?}");
    assert!(!part.exists());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn the_mismatch_names_the_expected_and_the_actual_hash_in_lowercase() {
    let good = payload(300);
    let served = good.clone();
    let fetcher = Scripted::new(move |_| Ok(body(200, &served, None, Some(300))));
    let dir = tempfile::tempdir().unwrap();
    let expected = sha_of(b"other").to_ascii_uppercase();

    let error = fetch(&fetcher, &dir.path().join("p.part"), &expected, None).unwrap_err();

    match error {
        UpdateError::ChecksumMismatch {
            expected: shown,
            actual,
            ..
        } => {
            assert_eq!(shown, sha_of(b"other"));
            assert_eq!(actual, sha_of(&good));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_upper_case_expected_hash_still_verifies() {
    let good = payload(300);
    let served = good.clone();
    let fetcher = Scripted::new(move |_| Ok(body(200, &served, None, Some(300))));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");

    fetch(
        &fetcher,
        &part,
        &sha_of(&good).to_ascii_uppercase(),
        Some(300),
    )
    .unwrap();

    assert_eq!(std::fs::read(&part).unwrap(), good);
}

#[test]
fn a_download_larger_than_announced_fails_the_hash_and_leaves_nothing() {
    let good = payload(4_000);
    let mut served = good.clone();
    served.extend_from_slice(&[0xAA; 4_000]);
    let fetcher = Scripted::new(move |_| Ok(body(200, &served, None, Some(4_000))));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");

    let result = fetch(&fetcher, &part, &sha_of(&good), Some(4_000));

    assert!(is_mismatch(&result), "{result:?}");
    assert!(!part.exists());
}

#[test]
fn a_download_cut_short_without_a_length_fails_the_hash_and_leaves_nothing() {
    let good = payload(4_000);
    let cut = good[..1_500].to_vec();
    let fetcher = Scripted::new(move |_| Ok(body(200, &cut, None, None)));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");

    let result = fetch(&fetcher, &part, &sha_of(&good), Some(4_000));

    assert!(is_mismatch(&result), "{result:?}");
    assert!(!part.exists());
}

#[test]
fn a_connection_that_always_closes_early_is_given_up_on_and_nothing_is_promoted() {
    let good = payload(4_000);
    let fetcher = Scripted::new(move |from| {
        let start = from as usize;
        let rest = &good[start..];
        Ok(body(
            if from > 0 { 206 } else { 200 },
            &rest[..rest.len().min(100)],
            (from > 0).then_some(from),
            Some(rest.len() as u64),
        ))
    });
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");

    let error = fetch(&fetcher, &part, &sha_of(&payload(4_000)), Some(4_000)).unwrap_err();

    assert!(matches!(error, UpdateError::Network { .. }), "{error}");
    assert_eq!(fetcher.requested().len(), 10, "ten attempts, no more");
    assert_eq!(std::fs::metadata(&part).unwrap().len(), 1_000);
}

#[test]
fn a_read_error_in_the_middle_of_the_body_is_a_network_error() {
    let fetcher = Scripted::new(|_| {
        Ok(Download {
            status: 200,
            content_length: Some(10),
            range_start: None,
            reader: Box::new(Failing),
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");

    let error = fetch(&fetcher, &part, &sha_of(b"x"), None).unwrap_err();

    assert!(matches!(error, UpdateError::Network { .. }), "{error}");
    assert_eq!(fetcher.requested().len(), 10);
}

#[test]
fn a_server_that_ignores_range_and_sends_the_whole_file_replaces_the_part() {
    let good = payload(6_000);
    let served = good.clone();
    let fetcher = Scripted::new(move |_| Ok(body(200, &served, None, Some(6_000))));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");
    std::fs::write(&part, &good[..2_000]).unwrap();

    fetch(&fetcher, &part, &sha_of(&good), Some(6_000)).unwrap();

    assert_eq!(fetcher.requested(), vec![2_000]);
    assert_eq!(std::fs::read(&part).unwrap(), good);
}

#[test]
fn a_whole_file_answer_does_not_append_to_a_part_of_the_wrong_bytes() {
    let good = payload(6_000);
    let served = good.clone();
    let fetcher = Scripted::new(move |_| Ok(body(200, &served, None, Some(6_000))));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");
    std::fs::write(&part, vec![0xEE; 2_000]).unwrap();

    fetch(&fetcher, &part, &sha_of(&good), Some(6_000)).unwrap();

    assert_eq!(std::fs::read(&part).unwrap(), good);
}

#[test]
fn a_partial_answer_starting_somewhere_else_is_refused_and_the_part_is_not_promoted() {
    let good = payload(6_000);
    let served = good.clone();
    let fetcher = Scripted::new(move |from| {
        Ok(body(
            206,
            &served[from as usize..],
            Some(from + 10),
            Some(6_000 - from),
        ))
    });
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");
    std::fs::write(&part, &good[..2_000]).unwrap();

    let error = fetch(&fetcher, &part, &sha_of(&good), Some(6_000)).unwrap_err();

    assert!(matches!(error, UpdateError::Network { .. }), "{error}");
    assert_eq!(
        std::fs::read(&part).unwrap(),
        good[..2_000],
        "the earlier bytes are untouched"
    );
}

#[test]
fn a_partial_answer_to_a_request_for_the_start_is_refused() {
    let good = payload(1_000);
    let served = good.clone();
    let fetcher = Scripted::new(move |_| Ok(body(206, &served, Some(0), Some(1_000))));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");

    let error = fetch(&fetcher, &part, &sha_of(&good), None).unwrap_err();

    assert!(matches!(error, UpdateError::Network { .. }), "{error}");
    assert!(!part.exists());
}

#[test]
fn a_part_from_another_file_resumed_by_a_compliant_server_fails_the_hash_and_is_removed() {
    let good = payload(6_000);
    let served = good.clone();
    let fetcher = Scripted::new(move |from| {
        Ok(body(
            206,
            &served[from as usize..],
            Some(from),
            Some(6_000 - from),
        ))
    });
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");
    std::fs::write(&part, vec![0x11; 2_500]).unwrap();

    let result = fetch(&fetcher, &part, &sha_of(&good), Some(6_000));

    assert!(is_mismatch(&result), "{result:?}");
    assert!(!part.exists());
}

#[test]
fn a_part_for_a_different_expected_hash_is_not_trusted_even_at_full_size() {
    let good = payload(3_000);
    let fetcher = Scripted::new(|_| panic!("a full-size part is verified, not fetched"));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");
    std::fs::write(
        &part,
        payload(3_001).iter().skip(1).copied().collect::<Vec<_>>(),
    )
    .unwrap();

    let result = fetch(&fetcher, &part, &sha_of(&good), Some(3_000));

    assert!(is_mismatch(&result), "{result:?}");
    assert!(!part.exists());
    assert!(fetcher.requested().is_empty());
}

#[test]
fn a_full_size_part_that_matches_is_accepted_without_a_request() {
    let good = payload(3_000);
    let fetcher = Scripted::new(|_| panic!("a verified part needs no download"));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");
    std::fs::write(&part, &good).unwrap();

    fetch(&fetcher, &part, &sha_of(&good), Some(3_000)).unwrap();

    assert!(fetcher.requested().is_empty());
    assert_eq!(std::fs::read(&part).unwrap(), good);
}

#[test]
fn a_part_larger_than_the_expected_size_is_discarded_and_the_download_starts_over() {
    let good = payload(2_000);
    let served = good.clone();
    let fetcher = Scripted::new(move |_| Ok(body(200, &served, None, Some(2_000))));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");
    std::fs::write(&part, vec![0x42; 9_000]).unwrap();

    fetch(&fetcher, &part, &sha_of(&good), Some(2_000)).unwrap();

    assert_eq!(fetcher.requested(), vec![0]);
    assert_eq!(std::fs::read(&part).unwrap(), good);
}

#[test]
fn a_range_the_server_calls_unsatisfiable_restarts_from_the_beginning() {
    let good = payload(2_000);
    let served = good.clone();
    let fetcher = Scripted::new(move |from| {
        if from > 0 {
            Err(UpdateError::HttpStatus {
                url: URL.to_string(),
                status: 416,
            })
        } else {
            Ok(body(200, &served, None, Some(2_000)))
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");
    std::fs::write(&part, vec![0x42; 500]).unwrap();

    fetch(&fetcher, &part, &sha_of(&good), None).unwrap();

    assert_eq!(fetcher.requested(), vec![500, 0]);
    assert_eq!(std::fs::read(&part).unwrap(), good);
}

#[test]
fn a_missing_file_is_not_retried() {
    let fetcher = Scripted::new(|_| {
        Err(UpdateError::HttpStatus {
            url: URL.to_string(),
            status: 404,
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");

    let error = fetch(&fetcher, &part, &sha_of(b"x"), None).unwrap_err();

    assert!(matches!(error, UpdateError::HttpStatus { status: 404, .. }));
    assert_eq!(fetcher.requested().len(), 1);
    assert!(!part.exists());
}

#[test]
fn a_busy_server_is_retried_until_it_answers() {
    let good = payload(1_000);
    let served = good.clone();
    let calls = Mutex::new(0u32);
    let fetcher = Scripted::new(move |_| {
        let mut calls = calls.lock().unwrap();
        *calls += 1;
        if *calls < 3 {
            Err(UpdateError::HttpStatus {
                url: URL.to_string(),
                status: 503,
            })
        } else {
            Ok(body(200, &served, None, Some(1_000)))
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");

    fetch(&fetcher, &part, &sha_of(&good), None).unwrap();

    assert_eq!(fetcher.requested().len(), 3);
}

#[test]
fn an_off_allowlist_download_url_is_refused_before_any_request() {
    let fetcher = Scripted::new(|_| panic!("the fetcher must not be reached"));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");
    for url in [
        "http://huggingface.co/a/b",
        "https://huggingface.co.evil.com/a/b",
        "https://evil.example/a/b",
    ] {
        let spec = DownloadSpec {
            item: "model",
            url,
            part: &part,
            expected_sha256: &sha_of(b"x"),
            expected_size: None,
        };
        let error = download_verified(&fetcher, &spec, &CancellationToken::new(), &mut |_, _| {})
            .unwrap_err();
        assert!(matches!(error, UpdateError::HostNotAllowed { .. }), "{url}");
    }
    assert!(fetcher.requested().is_empty());
    assert!(!part.exists());
}

#[test]
fn a_cancel_before_the_first_byte_stops_the_download_and_keeps_nothing() {
    let good = payload(1_000);
    let served = good.clone();
    let fetcher = Scripted::new(move |_| Ok(body(200, &served, None, Some(1_000))));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("p.part");
    let cancel = CancellationToken::new();
    cancel.cancel();
    let spec = DownloadSpec {
        item: "model",
        url: URL,
        part: &part,
        expected_sha256: &sha_of(&good),
        expected_size: None,
    };

    let error = download_verified(&fetcher, &spec, &cancel, &mut |_, _| {}).unwrap_err();

    assert!(matches!(error, UpdateError::Cancelled), "{error}");
    assert!(std::fs::metadata(&part).map_or(true, |meta| meta.len() == 0));
}

#[test]
fn the_part_folder_is_created_when_it_is_missing() {
    let good = payload(100);
    let served = good.clone();
    let fetcher = Scripted::new(move |_| Ok(body(200, &served, None, Some(100))));
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("deep/er/p.part");

    fetch(&fetcher, &part, &sha_of(&good), None).unwrap();

    assert!(part.is_file());
}

struct Endless {
    served: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Read for Endless {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        buffer.fill(7);
        self.served
            .fetch_add(buffer.len() as u64, std::sync::atomic::Ordering::Relaxed);
        Ok(buffer.len())
    }
}

#[test]
fn a_server_that_never_stops_sending_is_cut_off_just_past_the_expected_size() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    for (announced, expected) in [(Some(10_000), None), (None, Some(10_000))] {
        let served = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&served);
        let fetcher = Scripted::new(move |_| {
            Ok(Download {
                status: 200,
                content_length: announced,
                range_start: None,
                reader: Box::new(Endless {
                    served: Arc::clone(&counter),
                }),
            })
        });
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("model.gguf.part");

        let result = fetch(&fetcher, &part, &sha_of(&payload(10_000)), expected);

        assert!(is_mismatch(&result), "{result:?}");
        assert!(!part.exists());
        assert!(
            served.load(Ordering::Relaxed) <= 10_000 + 64 * 1024,
            "read {} bytes",
            served.load(Ordering::Relaxed)
        );
    }
}
