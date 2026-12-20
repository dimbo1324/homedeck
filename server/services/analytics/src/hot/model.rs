use jiff::Timestamp;
use knowledge_core::hot::{Features, Penalties, Weights};
use server_common::config::{HotPenalties, HotWeights};

/// A period the hot items are computed for: `from` inclusive, `to` exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub from: Timestamp,
    pub to: Timestamp,
}

impl Window {
    pub fn seconds(&self) -> i64 {
        (self.to.as_second() - self.from.as_second()).max(1)
    }

    /// Whole days, at least one: the grain of `term_daily`.
    pub fn days(&self) -> i32 {
        i32::try_from((self.seconds() + 43_200) / 86_400)
            .unwrap_or(i32::MAX)
            .max(1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Thread { chat_id: i64, thread_id: i64 },
    Cluster { cluster_id: i64 },
    Topic { topic_id: i64 },
}

impl ItemKind {
    pub fn item_type(self) -> &'static str {
        match self {
            Self::Thread { .. } => "thread",
            Self::Cluster { .. } => "dup_cluster",
            Self::Topic { .. } => "topic",
        }
    }

    pub fn item_id(self) -> String {
        match self {
            Self::Thread { chat_id, thread_id } => format!("{chat_id}:{thread_id}"),
            Self::Cluster { cluster_id } => cluster_id.to_string(),
            Self::Topic { topic_id } => topic_id.to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub kind: ItemKind,
    pub chat_ids: Vec<i64>,
    pub features: Features,
    /// The terms whose weekly deviation stands for the candidate's trend.
    pub terms: Vec<String>,
    pub label: Option<String>,
    /// A few messages that show what the candidate is about, `(chat_id, msg_id)`.
    pub members: Vec<(i64, i64)>,
}

#[derive(Debug, Clone)]
pub struct Scored {
    pub candidate: Candidate,
    pub score: f64,
}

pub fn weights_from(config: &HotWeights) -> Weights {
    Weights {
        msgs: config.msgs,
        authors: config.authors,
        replies: config.replies,
        views: config.views,
        forwards: config.forwards,
        reactions: config.reactions,
        spread: config.spread,
        trend: config.trend,
        relevance: config.relevance,
    }
}

pub fn penalties_from(config: &HotPenalties) -> Penalties {
    Penalties {
        spam: config.spam,
        service: config.service,
        stickers_only: config.stickers_only,
    }
}

pub fn weight_total(weights: &HotWeights) -> f64 {
    let w = weights_from(weights);
    w.msgs
        + w.authors
        + w.replies
        + w.views
        + w.forwards
        + w.reactions
        + w.spread
        + w.trend
        + w.relevance
}

#[allow(clippy::too_many_arguments)]
pub fn base_features(
    msgs: i64,
    authors: i64,
    replies: i64,
    views: i64,
    forwards: i64,
    reactions: i64,
    chats: usize,
) -> Features {
    Features {
        msgs: msgs as f64,
        authors: authors as f64,
        replies: replies as f64,
        views: views as f64,
        forwards: forwards as f64,
        reactions: reactions as f64,
        chats: chats as f64,
        ..Features::default()
    }
}

#[cfg(test)]
mod tests;
