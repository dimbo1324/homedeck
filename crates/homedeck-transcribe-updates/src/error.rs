/// Stable codes the interface translates.
pub mod code {
    pub const HOST_NOT_ALLOWED: &str = "host_not_allowed";
    pub const NETWORK: &str = "network";
    pub const HTTP_STATUS: &str = "http_status";
    pub const BAD_METADATA: &str = "bad_metadata";
    pub const CHECKSUM_MISMATCH: &str = "checksum_mismatch";
    pub const NO_CHECKSUM: &str = "no_checksum";
    pub const NO_ASSET: &str = "no_asset";
    pub const EXTRACT_FAILED: &str = "extract_failed";
    pub const SMOKE_TEST_FAILED: &str = "smoke_test_failed";
    pub const NOTHING_TO_ROLL_BACK: &str = "nothing_to_roll_back";
    pub const NOT_IN_CHECK: &str = "not_in_check";
    pub const CANCELLED: &str = "cancelled";
    pub const IO: &str = "io";
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("{url} is not on the list of hosts updates may reach")]
    HostNotAllowed { url: String },

    #[error("could not reach {url}: {reason}")]
    Network { url: String, reason: String },

    #[error("{url} answered {status}")]
    HttpStatus { url: String, status: u16 },

    #[error("unexpected answer from {source_name}: {reason}")]
    BadMetadata { source_name: String, reason: String },

    #[error("{item}: the downloaded file's SHA-256 is {actual}, expected {expected}")]
    ChecksumMismatch {
        item: String,
        expected: String,
        actual: String,
    },

    #[error("{item}: no published checksum to verify the download against")]
    NoChecksum { item: String },

    #[error("no engine build {asset} in release {version}")]
    NoAsset { asset: String, version: String },

    #[error("could not unpack {item}: {reason}")]
    Extract { item: String, reason: String },

    #[error("the new engine {version} did not start correctly: {reason}")]
    SmokeTest { version: String, reason: String },

    #[error("nothing to roll back for {item}")]
    NothingToRollBack { item: String },

    #[error("{item} is not in the check the selection was made from")]
    NotInCheck { item: String },

    #[error("cancelled")]
    Cancelled,

    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
}

impl UpdateError {
    pub fn code(&self) -> &'static str {
        match self {
            UpdateError::HostNotAllowed { .. } => code::HOST_NOT_ALLOWED,
            UpdateError::Network { .. } => code::NETWORK,
            UpdateError::HttpStatus { .. } => code::HTTP_STATUS,
            UpdateError::BadMetadata { .. } => code::BAD_METADATA,
            UpdateError::ChecksumMismatch { .. } => code::CHECKSUM_MISMATCH,
            UpdateError::NoChecksum { .. } => code::NO_CHECKSUM,
            UpdateError::NoAsset { .. } => code::NO_ASSET,
            UpdateError::Extract { .. } => code::EXTRACT_FAILED,
            UpdateError::SmokeTest { .. } => code::SMOKE_TEST_FAILED,
            UpdateError::NothingToRollBack { .. } => code::NOTHING_TO_ROLL_BACK,
            UpdateError::NotInCheck { .. } => code::NOT_IN_CHECK,
            UpdateError::Cancelled => code::CANCELLED,
            UpdateError::Io { .. } => code::IO,
        }
    }
}
