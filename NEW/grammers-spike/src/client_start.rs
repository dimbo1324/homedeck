use std::sync::Arc;
use std::time::Duration;

use grammers_client::Client;
use grammers_client::client::UpdateStream;
use grammers_client::sender::{
    AutoSleep, ConnectionParams, NoRetries, SenderPool, SenderPoolHandle, UpdatesConfiguration,
};
use grammers_client::session::updates::UpdatesLike;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::session::RusqliteSession;

pub struct Connected {
    pub client: Client,
    pub session: Arc<RusqliteSession>,
    pub handle: SenderPoolHandle,
    pub updates: Option<mpsc::Receiver<UpdatesLike>>,
    pub runner: JoinHandle<()>,
}

pub fn connection_params(sleep_on_flood: Option<Duration>) -> ConnectionParams {
    ConnectionParams {
        device_model: "HomeDeck".into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        retry_policy: match sleep_on_flood {
            None => Box::new(NoRetries),
            Some(threshold) => Box::new(AutoSleep {
                tries: std::num::NonZeroU32::new(1).unwrap(),
                threshold,
                io_errors_as_flood_of: None,
            }),
        },
        ..Default::default()
    }
}

pub fn start(session: Arc<RusqliteSession>, api_id: i32, params: ConnectionParams) -> Connected {
    let pool = SenderPool::with_configuration(Arc::clone(&session), api_id, params);
    let client = Client::new(pool.handle.clone());
    let handle = pool.handle.thin.clone();
    let runner = tokio::spawn(pool.runner.run());
    Connected {
        client,
        session,
        handle,
        updates: Some(pool.updates),
        runner,
    }
}

impl Connected {
    pub async fn update_stream(
        &mut self,
        catch_up: bool,
    ) -> Result<UpdateStream, Box<dyn std::error::Error + Send + Sync>> {
        let receiver = self.updates.take().expect("update stream already taken");
        self.client
            .stream_updates(receiver, UpdatesConfiguration { catch_up })
            .await
    }

    pub async fn shutdown(
        self,
        stream: Option<&UpdateStream>,
    ) -> Result<(), tokio::task::JoinError> {
        if let Some(stream) = stream {
            let _ = stream.sync_update_state().await;
        }
        self.handle.quit();
        self.runner.await
    }
}
