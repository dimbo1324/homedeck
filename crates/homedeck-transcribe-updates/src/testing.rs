use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::Mutex;

use homedeck_core::CancellationToken;
use homedeck_transcribe::{EngineBuild, TargetArch, TargetOs, ToolsLayout};

use crate::net::{Download, Fetcher};
use crate::util::hex;
use crate::{UpdateContext, UpdateError};

#[derive(Clone)]
pub(crate) struct FakeFile {
    pub bytes: Vec<u8>,
    pub honour_range: bool,
    pub cancel_after: Option<(CancellationToken, usize)>,
}

impl FakeFile {
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            honour_range: true,
            cancel_after: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct FakeFetcher {
    texts: Mutex<HashMap<String, Result<String, u16>>>,
    files: Mutex<HashMap<String, FakeFile>>,
    pub requests: Mutex<Vec<(String, u64)>>,
}

impl FakeFetcher {
    pub(crate) fn text(&self, url: &str, body: &str) {
        self.texts
            .lock()
            .unwrap()
            .insert(url.to_string(), Ok(body.to_string()));
    }

    pub(crate) fn status(&self, url: &str, status: u16) {
        self.texts
            .lock()
            .unwrap()
            .insert(url.to_string(), Err(status));
    }

    pub(crate) fn file(&self, url: &str, file: FakeFile) {
        self.files.lock().unwrap().insert(url.to_string(), file);
    }

    pub(crate) fn download_requests(&self, url: &str) -> Vec<u64> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(requested, _)| requested == url)
            .map(|(_, from)| *from)
            .collect()
    }
}

struct CancellingReader {
    inner: Cursor<Vec<u8>>,
    token: CancellationToken,
    after: usize,
    read: usize,
}

impl Read for CancellingReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let limit = buffer.len().min(1024);
        let count = self.inner.read(&mut buffer[..limit])?;
        self.read += count;
        if self.read >= self.after {
            self.token.cancel();
        }
        Ok(count)
    }
}

impl Fetcher for FakeFetcher {
    fn get_text(&self, url: &str) -> Result<String, UpdateError> {
        self.requests.lock().unwrap().push((url.to_string(), 0));
        match self.texts.lock().unwrap().get(url) {
            Some(Ok(body)) => Ok(body.clone()),
            Some(Err(status)) => Err(UpdateError::HttpStatus {
                url: url.to_string(),
                status: *status,
            }),
            None => Err(UpdateError::Network {
                url: url.to_string(),
                reason: "no fake answer".to_string(),
            }),
        }
    }

    fn open_download(&self, url: &str, range_from: u64) -> Result<Download, UpdateError> {
        self.requests
            .lock()
            .unwrap()
            .push((url.to_string(), range_from));
        let file = self
            .files
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .ok_or_else(|| UpdateError::Network {
                url: url.to_string(),
                reason: "no fake file".to_string(),
            })?;
        let (status, start) = if range_from > 0 && file.honour_range {
            (206, range_from as usize)
        } else {
            (200, 0)
        };
        let body = file.bytes[start..].to_vec();
        let content_length = Some(body.len() as u64);
        let inner = Cursor::new(body);
        let reader: Box<dyn Read + Send> = match file.cancel_after {
            Some((token, after)) => Box::new(CancellingReader {
                inner,
                token,
                after,
                read: 0,
            }),
            None => Box::new(inner),
        };
        Ok(Download {
            status,
            content_length,
            range_start: (status == 206).then_some(range_from),
            reader,
        })
    }
}

pub(crate) const ENGINE_REPO: &str = "acme/engine";
pub(crate) const VAD_REPO: &str = "acme/vad";
pub(crate) const VAD_FILE: &str = "vad.bin";
pub(crate) const MODEL_REPO: &str = "acme/m-GGUF";
pub(crate) const MODEL_FILE: &str = "m.gguf";
pub(crate) const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

pub(crate) const RELEASE_URL: &str = "https://api.github.com/repos/acme/engine/releases/latest";
pub(crate) const VAD_URL: &str = "https://huggingface.co/api/models/acme/vad?blobs=true";
pub(crate) const MODEL_URL: &str = "https://huggingface.co/api/models/acme/m-GGUF?blobs=true";
pub(crate) const AUTHOR_URL: &str =
    "https://huggingface.co/api/models?author=cstr&sort=lastModified&direction=-1&limit=50";
pub(crate) const CATALOG_URL: &str = "https://raw.githubusercontent.com/dimbo1324/homedeck/main/crates/homedeck-transcribe/catalog/models.json";

pub(crate) fn vad_download_url() -> String {
    format!("https://huggingface.co/{VAD_REPO}/resolve/{COMMIT}/{VAD_FILE}")
}

pub(crate) fn model_download_url() -> String {
    format!("https://huggingface.co/{MODEL_REPO}/resolve/{COMMIT}/{MODEL_FILE}")
}

pub(crate) fn engine_download_url(version: &str, asset: &str) -> String {
    format!("https://github.com/{ENGINE_REPO}/releases/download/v{version}/{asset}")
}

pub(crate) fn sha_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::digest(bytes))
}

pub(crate) fn release_json(version: &str, gpu_zip: &[u8], cpu_zip: &[u8], digests: bool) -> String {
    let digest = |bytes: &[u8]| {
        if digests {
            format!("\"digest\": \"sha256:{}\",", sha_of(bytes))
        } else {
            String::new()
        }
    };
    format!(
        r#"{{
  "url": "https://api.github.com/repos/acme/engine/releases/1",
  "tag_name": "v{version}",
  "name": "v{version}",
  "draft": false,
  "prerelease": false,
  "published_at": "2026-12-01T10:20:30Z",
  "html_url": "https://github.com/acme/engine/releases/tag/v{version}",
  "assets": [
    {{"name": "engine-gpu.zip", "size": {gpu_size}, {gpu_digest} "content_type": "application/zip",
      "browser_download_url": "https://github.com/acme/engine/releases/download/v{version}/engine-gpu.zip"}},
    {{"name": "engine-cpu.zip", "size": {cpu_size}, {cpu_digest} "content_type": "application/zip",
      "browser_download_url": "https://github.com/acme/engine/releases/download/v{version}/engine-cpu.zip"}}
  ]
}}"#,
        gpu_size = gpu_zip.len(),
        cpu_size = cpu_zip.len(),
        gpu_digest = digest(gpu_zip),
        cpu_digest = digest(cpu_zip),
    )
}

pub(crate) fn repo_json(repo: &str, file: &str, bytes: &[u8], modified: &str) -> String {
    format!(
        r#"{{
  "_id": "6650a1",
  "id": "{repo}",
  "modelId": "{repo}",
  "sha": "{COMMIT}",
  "lastModified": "{modified}",
  "private": false,
  "siblings": [
    {{"rfilename": ".gitattributes", "size": 1519, "blobId": "aa"}},
    {{"rfilename": "{file}", "size": {size}, "blobId": "bb",
      "lfs": {{"sha256": "{sha}", "size": {size}, "pointerSize": 134}}}}
  ]
}}"#,
        size = bytes.len(),
        sha = sha_of(bytes),
    )
}

pub(crate) fn zip_with_executable(name: &str, contents: &[u8]) -> Vec<u8> {
    use zip::CompressionMethod;
    use zip::write::SimpleFileOptions;
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .unix_permissions(0o755);
    writer
        .start_file(format!("engine-1/bin/{name}"), options)
        .unwrap();
    writer.write_all(contents).unwrap();
    writer.start_file("engine-1/README.txt", options).unwrap();
    writer.write_all(b"readme").unwrap();
    writer.finish().unwrap().into_inner()
}

const LOCAL_CATALOG: &str = r#"{
  "schema_version": 1,
  "engine": {
    "github_repo": "acme/engine",
    "assets": [
      {"os": "windows", "arch": "x86_64", "build": "gpu", "asset": "engine-gpu.zip", "executable": "crispasr.exe"},
      {"os": "windows", "arch": "x86_64", "build": "cpu", "asset": "engine-cpu.zip", "executable": "crispasr.exe"}
    ]
  },
  "models": [
    {"id": "m-test", "title": "Test model", "backend": "whisper", "engine_backend": "whisper",
     "source": {"repo": "acme/m-GGUF", "file": "m.gguf"}, "approx_ram_mb": 100, "license": "mit"}
  ],
  "companions": [
    {"id": "vad-test", "role": "vad", "title": "Test VAD",
     "source": {"repo": "acme/vad", "file": "vad.bin"}, "license": "mit"}
  ]
}"#;

pub(crate) struct Fixture {
    _dir: tempfile::TempDir,
    pub ctx: UpdateContext,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        Self::with_smoke(|path, _| {
            let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
            Ok(text.rsplit(' ').next().unwrap_or_default().to_string())
        })
    }

    pub(crate) fn with_smoke(
        smoke: impl Fn(&Path, &[String]) -> Result<String, String> + Send + Sync + 'static,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        std::fs::create_dir_all(layout.catalog_dir()).unwrap();
        std::fs::write(layout.local_catalog_file(), LOCAL_CATALOG).unwrap();
        let ctx = UpdateContext {
            layout,
            platform: (TargetOs::Windows, TargetArch::X86_64),
            installed_engine_version: Box::new(|_: EngineBuild| None),
            smoke_test: Box::new(smoke),
        };
        Self { _dir: dir, ctx }
    }

    pub(crate) fn layout(&self) -> &ToolsLayout {
        &self.ctx.layout
    }

    pub(crate) fn state(&self) -> homedeck_transcribe::InstallState {
        self.layout().read_install_state().unwrap()
    }
}
