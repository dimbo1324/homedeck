//! `/readyz`: the engine and ffmpeg must be on disk.

use std::path::PathBuf;

use async_trait::async_trait;
use server_common::health::ReadinessCheck;

pub(crate) struct ToolsReady {
    pub(crate) name: &'static str,
    pub(crate) path: PathBuf,
}

#[async_trait]
impl ReadinessCheck for ToolsReady {
    fn name(&self) -> &'static str {
        self.name
    }

    async fn check(&self) -> Result<(), String> {
        match tokio::fs::metadata(&self.path).await {
            Ok(metadata) if metadata.is_file() => Ok(()),
            _ => Err(format!("{} is not there", self.path.display())),
        }
    }
}
