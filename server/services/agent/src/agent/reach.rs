//! What a question may reach on a machine without a local model: a `local_only` chat is not
//! given to a cloud model at all, so it is left out, and the answer says how many were.

use server_db::PgPool;

use crate::error::AgentError;

pub(super) const ONLY_PRIVATE: &str = "Чаты, о которых вы спросили, приватные, поэтому я их пропустил: на этом компьютере нет локальной модели, а приватные чаты нельзя отдавать облачной.";

pub(super) struct Reach {
    pub public: Vec<i64>,
    pub private_left_out: usize,
}

impl Reach {
    pub(super) async fn of(pool: &PgPool, chat_ids: Option<&[i64]>) -> Result<Self, AgentError> {
        let rows: Vec<(i64, bool)> = sqlx::query_as(
            "SELECT chat_id, local_only FROM chats
             WHERE $1::bigint[] IS NULL OR chat_id = ANY($1) ORDER BY chat_id",
        )
        .bind(chat_ids.map(<[i64]>::to_vec))
        .fetch_all(pool)
        .await?;
        let private_left_out = rows.iter().filter(|(_, private)| *private).count();
        let public = rows
            .into_iter()
            .filter_map(|(id, private)| (!private).then_some(id))
            .collect();
        Ok(Self {
            public,
            private_left_out,
        })
    }

    pub(super) fn nothing_to_read(&self) -> bool {
        self.public.is_empty() && self.private_left_out > 0
    }
}

/// Whether any of the messages a conversation has shown belongs to a `local_only` chat.
pub(super) async fn touched_private(
    pool: &PgPool,
    returned: &[(i64, i64)],
) -> Result<bool, AgentError> {
    if returned.is_empty() {
        return Ok(false);
    }
    let mut chat_ids: Vec<i64> = returned.iter().map(|(chat_id, _)| *chat_id).collect();
    chat_ids.sort_unstable();
    chat_ids.dedup();
    let (found,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM chats WHERE local_only AND chat_id = ANY($1))",
    )
    .bind(chat_ids)
    .fetch_one(pool)
    .await?;
    Ok(found)
}

pub(super) fn with_left_out(text: String, private_left_out: usize) -> String {
    if private_left_out == 0 {
        return text;
    }
    format!(
        "{text}\n\nПриватных чатов оставлено без внимания: {private_left_out} (на этом компьютере нет локальной модели)."
    )
}

#[cfg(test)]
mod tests;
