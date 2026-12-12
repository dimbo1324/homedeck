#![allow(dead_code, unused)]
use std::future::Future;

use grammers_client::client::{
    DialogIter, DownloadIter, LoginToken, MessageIter, PasswordToken, UpdateStream,
};
use grammers_client::message::Message;
use grammers_client::peer::{Dialog, Peer};
use grammers_client::sender::{SenderPoolHandle, SenderPoolRunner, UpdatesReceiver};
use grammers_client::session::types::PeerRef;
use grammers_client::update::Update;
use grammers_client::{Client, SignInError, tl};

fn send<T: Send>() {}
fn sync<T: Sync>() {}
fn send_fut<F: Future + Send>(_: F) {}

fn types_are_send_and_sync() {
    send::<Client>();
    sync::<Client>();
    send::<SenderPoolRunner>();
    send::<SenderPoolHandle>();
    sync::<SenderPoolHandle>();
    send::<UpdateStream>();
    send::<UpdatesReceiver>();
    send::<Message>();
    sync::<Message>();
    send::<Update>();
    send::<Peer>();
    send::<Dialog>();
    send::<DialogIter>();
    send::<MessageIter>();
    send::<DownloadIter>();
    send::<LoginToken>();
    send::<PasswordToken>();
    send::<SignInError>();
    send::<grammers_client::InvocationError>();
    send::<tl::enums::Message>();
    sync::<tl::enums::Message>();
}

fn futures_are_send(
    client: Client,
    peer: PeerRef,
    mut stream: UpdateStream,
    token: LoginToken,
    ptoken: PasswordToken,
) {
    send_fut(client.is_authorized());
    send_fut(client.request_login_code("", ""));
    send_fut(client.sign_in(&token, ""));
    send_fut(client.check_password(ptoken, "x"));
    send_fut(client.sign_out());
    send_fut(client.invoke(&tl::functions::updates::GetState {}));
    send_fut(client.get_messages_by_id(peer, &[1]));
    send_fut(client.get_me());
    send_fut(async { client.iter_dialogs().next().await });
    send_fut(async { client.iter_messages(peer).next().await });
    send_fut(async {
        client
            .iter_download(&grammers_client::media::Media::Dice(todo!()))
            .next()
            .await
    });
    send_fut(stream.next());
    send_fut(stream.sync_update_state());
    send_fut(client.resolve_username("x"));
}

fn runner_future_is_send(runner: SenderPoolRunner) {
    send_fut(runner.run());
}
