use std::collections::BTreeMap;

use crate::state::ChunkInfo;

/// The parts a trim removes whole, and the part it cuts after `skip` records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrimPlan {
    pub target: u64,
    pub whole: Vec<String>,
    pub boundary: Option<String>,
    pub skip: u64,
}

/// `None` when `pct` percent of the records is less than one record.
pub fn plan_trim(chunks: &BTreeMap<String, ChunkInfo>, pct: u8) -> Option<TrimPlan> {
    let total: u64 = chunks.values().map(|chunk| chunk.records).sum();
    let target = total * u64::from(pct) / 100;
    if target == 0 {
        return None;
    }
    let mut whole = Vec::new();
    let mut removed = 0;
    for (key, chunk) in chunks {
        if removed + chunk.records > target {
            let skip = target - removed;
            return Some(TrimPlan {
                target,
                whole,
                boundary: (skip > 0).then(|| key.clone()),
                skip,
            });
        }
        whole.push(key.clone());
        removed += chunk.records;
    }
    Some(TrimPlan {
        target,
        whole,
        boundary: None,
        skip: 0,
    })
}
