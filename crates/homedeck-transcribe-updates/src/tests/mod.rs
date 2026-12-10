mod apply_tests;
mod catalog_tests;
mod check_tests;
mod download_tests;
mod install_tests;
mod live_tests;
mod redirect_tests;
mod retry_tests;
mod rollback_tests;
mod sources_tests;
mod unpack_tests;
mod zip_tests;

use crate::testing::*;

pub(super) const VAD_BYTES: &[u8] = b"vad model, version two";
pub(super) const MODEL_BYTES: &[u8] = b"a recognition model";

pub(super) fn engine_zips(version: &str) -> (Vec<u8>, Vec<u8>) {
    (
        zip_with_executable("crispasr.exe", format!("gpu {version}").as_bytes()),
        zip_with_executable("crispasr.exe", format!("cpu {version}").as_bytes()),
    )
}

/// Every source answering, with the engine at `version`, the vad and the model published,
/// and the catalog identical to the built-in one.
pub(super) fn healthy_world(version: &str) -> FakeFetcher {
    let fetcher = FakeFetcher::default();
    let (gpu, cpu) = engine_zips(version);
    fetcher.text(RELEASE_URL, &release_json(version, &gpu, &cpu, true));
    fetcher.text(
        VAD_URL,
        &repo_json(VAD_REPO, VAD_FILE, VAD_BYTES, "2026-11-01T08:00:00.123Z"),
    );
    fetcher.text(
        MODEL_URL,
        &repo_json(MODEL_REPO, MODEL_FILE, MODEL_BYTES, "2026-11-02T09:00:00Z"),
    );
    fetcher.text(AUTHOR_URL, "[]");
    fetcher.text(
        CATALOG_URL,
        &serde_json::to_string(&homedeck_transcribe::catalog::built_in()).unwrap(),
    );
    fetcher.file(
        &engine_download_url(version, "engine-gpu.zip"),
        FakeFile::new(gpu),
    );
    fetcher.file(
        &engine_download_url(version, "engine-cpu.zip"),
        FakeFile::new(cpu),
    );
    fetcher.file(&vad_download_url(), FakeFile::new(VAD_BYTES.to_vec()));
    fetcher.file(&model_download_url(), FakeFile::new(MODEL_BYTES.to_vec()));
    fetcher
}
