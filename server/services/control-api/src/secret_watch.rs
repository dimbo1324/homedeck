//! Secret reminders (Q73 item 15): once a day every secret that can be asked is asked whether
//! it still works, and the owner hears once when one stops, once when it works again, and
//! ahead of an expiry date written in `[secrets.expires]`.
//!
//! Who can ask whom: the control API has no way out to the internet. The bot's token is
//! tried by the bot itself and reported to `POST /v1/secrets/bot-token`; the model providers'
//! keys are tried by LiteLLM (`GET /health`), which the control API reaches on the internal
//! network; the Telegram session is read from the collector's status. A secret's value,
//! length or part is never read, logged, stored or sent: only its name and a verdict, and a
//! provider's error text is classified and dropped.

pub(crate) mod decision;
mod litellm;
mod run;
mod telegram;

#[cfg(test)]
pub(crate) use run::pass;
pub(crate) use run::{record_bot_token, run, statuses};

#[cfg(test)]
mod tests;
