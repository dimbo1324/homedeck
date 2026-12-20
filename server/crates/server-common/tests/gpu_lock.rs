mod support;

use server_common::CommonError;
use server_common::gpu_lock::try_acquire;

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_second_holder_is_told_who_has_the_gpu_until_it_is_released() {
    let nats = support::start().await;
    let first = try_acquire(&nats.bus, "transcriber").await.unwrap();
    match try_acquire(&nats.bus, "vision").await {
        Err(CommonError::GpuBusy { holder }) => assert_eq!(holder, "transcriber"),
        other => panic!("expected GpuBusy, got {:?}", other.map(|_| ())),
    }
    first.release().await;
    let second = try_acquire(&nats.bus, "vision").await.unwrap();
    second.release().await;
}
