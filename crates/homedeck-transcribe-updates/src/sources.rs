use serde::Deserialize;

use crate::UpdateError;
use crate::net::{Fetcher, get_text};
use crate::util::{
    encode_segment, is_repo_id, is_revision, normalise_sha256, normalise_utc, version_from_tag,
};

pub(crate) const CATALOG_URL_PREFIX: &str =
    "https://raw.githubusercontent.com/dimbo1324/homedeck/main/";

fn bad(source_name: &str, reason: impl Into<String>) -> UpdateError {
    UpdateError::BadMetadata {
        source_name: source_name.to_string(),
        reason: reason.into(),
    }
}

fn parse<T: for<'de> Deserialize<'de>>(source_name: &str, text: &str) -> Result<T, UpdateError> {
    serde_json::from_str(text).map_err(|error| bad(source_name, error.to_string()))
}

#[derive(Debug, Deserialize)]
struct ReleaseJson {
    tag_name: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<AssetJson>,
}

#[derive(Debug, Deserialize)]
struct AssetJson {
    name: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    digest: Option<String>,
}

/// An engine release on GitHub.
#[derive(Debug)]
pub(crate) struct Release {
    pub repo: String,
    pub version: String,
    pub html_url: Option<String>,
    pub published_utc: Option<String>,
    assets: Vec<AssetJson>,
}

pub(crate) struct ReleaseAsset<'a> {
    pub name: &'a str,
    pub size: Option<u64>,
    /// Lowercase hex from the published `sha256:` digest.
    pub sha256: Option<String>,
}

impl Release {
    pub(crate) fn asset(&self, name: &str) -> Option<ReleaseAsset<'_>> {
        self.assets
            .iter()
            .find(|asset| asset.name == name)
            .map(|asset| ReleaseAsset {
                name: &asset.name,
                size: asset.size,
                sha256: asset.digest.as_deref().and_then(normalise_sha256),
            })
    }
}

pub(crate) fn engine_download_url(repo: &str, tag: &str, asset: &str) -> String {
    format!(
        "https://github.com/{repo}/releases/download/{}/{}",
        encode_segment(tag),
        encode_segment(asset)
    )
}

/// The tag a release page URL names (`…/releases/tag/v0.8.58`); the conventional `v` plus
/// the version when the URL says nothing.
pub(crate) fn tag_of(release_url: Option<&str>, version: &str) -> String {
    release_url
        .and_then(|url| url.split_once("/releases/tag/"))
        .map(|(_, tag)| tag.split(['?', '#', '/']).next().unwrap_or(tag))
        .filter(|tag| is_revision(tag))
        .map_or_else(|| format!("v{version}"), str::to_string)
}

pub(crate) fn fetch_release(fetcher: &dyn Fetcher, repo: &str) -> Result<Release, UpdateError> {
    let source = "the engine release";
    if !is_repo_id(repo) {
        return Err(bad(source, format!("{repo:?} is not a GitHub repository")));
    }
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let json: ReleaseJson = parse(source, &get_text(fetcher, &url)?)?;
    let version = version_from_tag(&json.tag_name);
    if version.is_empty() {
        return Err(bad(source, "the release has no tag"));
    }
    Ok(Release {
        repo: repo.to_string(),
        version,
        html_url: json.html_url,
        published_utc: json.published_at.as_deref().map(normalise_utc),
        assets: json.assets,
    })
}

#[derive(Debug, Deserialize)]
struct RepoJson {
    #[serde(default)]
    sha: Option<String>,
    #[serde(default, rename = "lastModified")]
    last_modified: Option<String>,
    #[serde(default)]
    siblings: Vec<SiblingJson>,
}

#[derive(Debug, Deserialize)]
struct SiblingJson {
    rfilename: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    lfs: Option<LfsJson>,
}

#[derive(Debug, Deserialize)]
struct LfsJson {
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Clone)]
pub(crate) struct Sibling {
    pub name: String,
    pub size: Option<u64>,
    pub sha256: Option<String>,
}

/// A Hugging Face repository at one commit.
#[derive(Debug, Clone)]
pub(crate) struct RepoInfo {
    pub sha: String,
    pub last_modified_utc: Option<String>,
    pub siblings: Vec<Sibling>,
}

impl RepoInfo {
    pub(crate) fn sibling(&self, file: &str) -> Option<&Sibling> {
        self.siblings.iter().find(|sibling| sibling.name == file)
    }
}

pub(crate) fn fetch_repo(
    fetcher: &dyn Fetcher,
    repo: &str,
    revision: Option<&str>,
) -> Result<RepoInfo, UpdateError> {
    let source = "the model repository";
    if !is_repo_id(repo) {
        return Err(bad(
            source,
            format!("{repo:?} is not a Hugging Face repository"),
        ));
    }
    let url = match revision {
        Some(revision) if !is_revision(revision) => {
            return Err(bad(source, format!("{revision:?} is not a revision")));
        }
        Some(revision) => {
            format!("https://huggingface.co/api/models/{repo}/revision/{revision}?blobs=true")
        }
        None => format!("https://huggingface.co/api/models/{repo}?blobs=true"),
    };
    let json: RepoJson = parse(source, &get_text(fetcher, &url)?)?;
    let sha = json
        .sha
        .filter(|sha| is_revision(sha))
        .ok_or_else(|| bad(source, format!("{repo} has no commit id")))?;
    Ok(RepoInfo {
        sha,
        last_modified_utc: json.last_modified.as_deref().map(normalise_utc),
        siblings: json
            .siblings
            .into_iter()
            .map(|sibling| {
                let lfs_sha = sibling
                    .lfs
                    .as_ref()
                    .and_then(|lfs| lfs.sha256.as_deref())
                    .and_then(normalise_sha256);
                Sibling {
                    size: sibling
                        .size
                        .or(sibling.lfs.as_ref().and_then(|lfs| lfs.size)),
                    name: sibling.rfilename,
                    sha256: lfs_sha,
                }
            })
            .collect(),
    })
}

pub(crate) fn resolve_url(repo: &str, commit: &str, file: &str) -> String {
    format!(
        "https://huggingface.co/{repo}/resolve/{commit}/{}",
        encode_segment(file)
    )
}

#[derive(Debug, Deserialize)]
struct AuthorModelJson {
    #[serde(default)]
    id: Option<String>,
    #[serde(default, rename = "modelId")]
    model_id: Option<String>,
    #[serde(default, rename = "lastModified")]
    last_modified: Option<String>,
    #[serde(default, rename = "createdAt")]
    created_at: Option<String>,
    #[serde(default)]
    pipeline_tag: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}

pub(crate) struct AuthorModel {
    pub id: String,
    pub published_utc: Option<String>,
    /// Hugging Face files it under speech recognition, by its pipeline or its tags. An
    /// author publishes text, image and speech-synthesis models too; only these are news
    /// for a transcription module.
    pub speech_recognition: bool,
}

const SPEECH_RECOGNITION_TAGS: [&str; 3] =
    ["automatic-speech-recognition", "speech-recognition", "asr"];

pub(crate) fn fetch_author_models(
    fetcher: &dyn Fetcher,
    author: &str,
) -> Result<Vec<AuthorModel>, UpdateError> {
    let url = format!(
        "https://huggingface.co/api/models?author={}&sort=lastModified&direction=-1&limit=50",
        encode_segment(author)
    );
    let json: Vec<AuthorModelJson> = parse("the model list", &get_text(fetcher, &url)?)?;
    Ok(json
        .into_iter()
        .filter_map(|model| {
            let id = model.id.or(model.model_id)?;
            let published = model.last_modified.or(model.created_at);
            let speech_recognition = model
                .pipeline_tag
                .iter()
                .chain(model.tags.iter())
                .any(|tag| SPEECH_RECOGNITION_TAGS.contains(&tag.to_ascii_lowercase().as_str()));
            Some(AuthorModel {
                id,
                speech_recognition,
                published_utc: published.as_deref().map(normalise_utc),
            })
        })
        .collect())
}
