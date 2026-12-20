//! Search pages in Valkey for a minute (spec §5.5): the same question asked twice in a row,
//! by a person who pressed a button again, is answered from memory. A cache that cannot be
//! reached never fails a search.

use redis::AsyncCommands;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use server_common::cache_keys;
use sha2::{Digest, Sha256};

use crate::context::{SourceInfo, ToolEnv};

#[derive(Serialize, Deserialize)]
pub(crate) struct CachedPage {
    pub value: Value,
    pub sources: Vec<SourceInfo>,
    pub chats: Vec<i64>,
}

pub(crate) fn key_of(request: &Value) -> String {
    let digest = Sha256::digest(request.to_string().as_bytes());
    cache_keys::search(&hex::encode(digest))
}

pub(crate) async fn get(env: &ToolEnv, key: &str) -> Option<CachedPage> {
    let mut connection = env.valkey.clone()?;
    let stored: Option<String> = match connection.get(key).await {
        Ok(stored) => stored,
        Err(error) => {
            tracing::warn!(%error, "search cache read failed");
            return None;
        }
    };
    serde_json::from_str(&stored?).ok()
}

pub(crate) async fn put(env: &ToolEnv, key: &str, page: &CachedPage) {
    let Some(mut connection) = env.valkey.clone() else {
        return;
    };
    let ttl = env.config.search.cache_seconds;
    if ttl == 0 {
        return;
    }
    let Ok(text) = serde_json::to_string(page) else {
        return;
    };
    let stored: redis::RedisResult<()> = connection.set_ex(key, text, ttl).await;
    if let Err(error) = stored {
        tracing::warn!(%error, "search cache write failed");
    }
}

#[cfg(test)]
mod tests;
