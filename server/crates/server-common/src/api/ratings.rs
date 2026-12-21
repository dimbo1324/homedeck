//! `POST /v1/answers/{id}/rating` (Q73 item 10): the owner's thumb up or down under an answer.
//! The id is `AskResponse::answer_id`. Neither body holds the question or the answer's text.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rating {
    Up,
    Down,
}

impl Rating {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "up" => Some(Self::Up),
            "down" => Some(Self::Down),
            _ => None,
        }
    }

    /// What `answer_ratings.rating` stores.
    pub fn stored(self) -> i16 {
        match self {
            Self::Up => 1,
            Self::Down => -1,
        }
    }

    pub fn from_stored(value: i16) -> Option<Self> {
        match value {
            1 => Some(Self::Up),
            -1 => Some(Self::Down),
            _ => None,
        }
    }
}

/// A button the owner pressed. `up` and `down` toggle: pressing the rating an answer already
/// has withdraws it; `none` withdraws whatever there is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RateAction {
    Up,
    Down,
    #[serde(rename = "none")]
    Withdraw,
}

impl RateAction {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "up" => Some(Self::Up),
            "down" => Some(Self::Down),
            "none" => Some(Self::Withdraw),
            _ => None,
        }
    }

    /// The rating an answer has after this action, given the one it has now.
    pub fn apply(self, current: Option<Rating>) -> Option<Rating> {
        let pressed = match self {
            Self::Up => Rating::Up,
            Self::Down => Rating::Down,
            Self::Withdraw => return None,
        };
        if current == Some(pressed) {
            None
        } else {
            Some(pressed)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateRequest {
    pub rating: RateAction,
}

/// The rating the answer has now; `None` after a withdrawal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateResponse {
    pub answer_id: i64,
    pub rating: Option<Rating>,
}

#[cfg(test)]
mod tests;
