use homedeck_telegram::{Level, ServiceEvent};
use tokio::sync::mpsc;

use super::*;

fn log(message: &str) -> ServiceEvent {
    ServiceEvent::Log {
        level: Level::Info,
        component: "test",
        chat_id: None,
        message: message.to_string(),
    }
}

#[tokio::test]
async fn events_are_forwarded_in_order_and_the_pump_ends_when_the_facade_drops_its_end() {
    let (sender, receiver) = crossbeam_channel::unbounded();
    let (out, mut forwarded) = mpsc::unbounded_channel();
    let handle = spawn(receiver, out, CancellationToken::new());
    for text in ["a", "b", "c"] {
        sender.send(log(text)).unwrap();
    }
    drop(sender);
    handle.await.unwrap();
    let mut seen = Vec::new();
    while let Some(ServiceEvent::Log { message, .. }) = forwarded.recv().await {
        seen.push(message);
    }
    assert_eq!(seen, ["a", "b", "c"]);
}

#[tokio::test]
async fn the_pump_ends_when_nobody_listens_any_more() {
    let (sender, receiver) = crossbeam_channel::unbounded();
    let (out, forwarded) = mpsc::unbounded_channel();
    drop(forwarded);
    let handle = spawn(receiver, out, CancellationToken::new());
    sender.send(log("lost")).unwrap();
    handle.await.unwrap();
}
