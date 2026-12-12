//! A flood wait is slept off exactly as long as Telegram asked, then the same call repeats.
//! The library sleeps off the short ones itself, so these are the long ones.

use std::time::Duration;

use crate::error::GatewayError;
use crate::events::{Level, Notifier};
use crate::worker::LONG_FLOOD_SECONDS;

pub(crate) async fn retry_on_flood<T>(
    notifier: &Notifier,
    chat_id: Option<i64>,
    mut operation: impl AsyncFnMut() -> Result<T, GatewayError>,
) -> Result<T, GatewayError> {
    loop {
        match operation().await {
            Err(GatewayError::FloodWait(seconds)) => {
                notifier.log(
                    Level::Warning,
                    "flood",
                    chat_id,
                    format!("flood wait {seconds} s"),
                );
                if seconds > LONG_FLOOD_SECONDS {
                    notifier.notify(
                        Level::Warning,
                        chat_id,
                        "flood_wait",
                        format!("Telegram asked to wait {seconds} s"),
                    );
                }
                tokio::time::sleep(Duration::from_secs(u64::from(seconds))).await;
            }
            other => return other,
        }
    }
}
