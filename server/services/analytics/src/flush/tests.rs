use crate::sketch::{CountMin, HyperLogLog, SketchError, TopK};

use super::{clamp_i32, merged};

fn cms_with(key: &[u8], count: u32) -> CountMin {
    let mut sketch = CountMin::new();
    sketch.add(key, count);
    sketch
}

#[test]
fn nothing_stored_means_the_delta_is_written_as_it_is() {
    let delta = cms_with(b"a", 2);
    let result = merged(None, &delta, 1, CountMin::decode, |s, d| s.merge(d));
    assert_eq!(result, delta);
}

#[test]
fn a_stored_sketch_is_merged_with_the_delta() {
    let stored = cms_with(b"a", 3);
    let delta = cms_with(b"a", 2);
    let result = merged(
        Some(stored.encode()),
        &delta,
        1,
        CountMin::decode,
        |s, d| s.merge(d),
    );
    assert_eq!(result.estimate(b"a"), 5);
    assert_eq!(result.total(), 5);
}

#[test]
fn an_unreadable_stored_sketch_is_replaced_by_the_delta() {
    let delta = cms_with(b"a", 2);
    let result = merged(Some(vec![1, 2, 3]), &delta, 1, CountMin::decode, |s, d| {
        s.merge(d)
    });
    assert_eq!(result, delta);
}

#[test]
fn a_stored_sketch_of_another_shape_is_replaced_by_the_delta() {
    let delta = cms_with(b"a", 2);
    let other = CountMin::with_shape(10, 2);
    let result = merged(Some(other.encode()), &delta, 1, CountMin::decode, |s, d| {
        s.merge(d)
    });
    assert_eq!(result, delta);
}

#[test]
fn top_k_and_authors_merge_through_the_same_helper() {
    let mut stored = TopK::new();
    stored.add("bank", 4);
    let mut delta = TopK::new();
    delta.add("bank", 1);
    let result = merged(Some(stored.encode()), &delta, 1, TopK::decode, |s, d| {
        s.merge(d);
        Ok::<(), SketchError>(())
    });
    assert_eq!(result.top()[0].count, 5);

    let mut hll = HyperLogLog::new();
    hll.add_i64(1);
    let mut other = HyperLogLog::new();
    other.add_i64(2);
    let result = merged(
        Some(hll.encode()),
        &other,
        1,
        HyperLogLog::decode,
        |s, d| {
            s.merge(d);
            Ok(())
        },
    );
    assert_eq!(result.estimate(), 2);
}

#[test]
fn counts_beyond_i32_are_clamped() {
    assert_eq!(clamp_i32(5), 5);
    assert_eq!(clamp_i32(u64::MAX), i32::MAX);
}

mod cycle {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use async_trait::async_trait;
    use jiff::Timestamp;
    use jiff::civil::Date;
    use tokio_util::sync::CancellationToken;

    use crate::counters::{Counters, DayDelta, MAX_LIVE_DELTAS, Observation};
    use crate::error::{AnalyticsError, Result};
    use crate::flush::{DeltaStore, Flusher};

    #[derive(Default)]
    struct FakeStore {
        written: Mutex<Vec<(Date, i64, u64)>>,
        failing_chats: Mutex<Vec<i64>>,
    }

    #[async_trait]
    impl DeltaStore for FakeStore {
        async fn persist(&self, day: Date, chat_id: i64, delta: &DayDelta) -> Result<()> {
            if self.failing_chats.lock().unwrap().contains(&chat_id) {
                return Err(AnalyticsError::Period("store down".to_string()));
            }
            self.written
                .lock()
                .unwrap()
                .push((day, chat_id, delta.messages));
            Ok(())
        }
    }

    fn observe(counters: &Counters, chat_id: i64, day: &str) {
        counters.observe(&Observation {
            chat_id,
            at: format!("{day}T10:00:00Z").parse::<Timestamp>().unwrap(),
            text: Some("открытие счёта в банке для нерезидентов"),
            sender_id: Some(1),
            is_reply: false,
            views: 0,
            forwards: 0,
            reactions: 0,
        });
    }

    fn setup() -> (Arc<FakeStore>, Arc<Counters>, Arc<Flusher>) {
        let store = Arc::new(FakeStore::default());
        let counters = Arc::new(Counters::default());
        let flusher = Arc::new(Flusher::with_store(store.clone(), counters.clone()));
        (store, counters, flusher)
    }

    #[tokio::test]
    async fn a_flush_writes_every_delta_and_empties_the_counters() {
        let (store, counters, flusher) = setup();
        observe(&counters, 1, "2026-12-20");
        observe(&counters, 1, "2026-12-20");
        observe(&counters, 2, "2026-12-20");
        assert_eq!(flusher.flush().await.unwrap(), 2);
        let mut written = store.written.lock().unwrap().clone();
        written.sort();
        assert_eq!(
            written
                .iter()
                .map(|(_, chat, messages)| (*chat, *messages))
                .collect::<Vec<_>>(),
            vec![(1, 2), (2, 1)]
        );
        assert_eq!(counters.live(), 0);
        assert_eq!(flusher.flush().await.unwrap(), 0);
    }

    #[tokio::test]
    async fn a_failed_delta_is_put_back_while_the_others_are_written() {
        let (store, counters, flusher) = setup();
        observe(&counters, 1, "2026-12-20");
        observe(&counters, 2, "2026-12-20");
        store.failing_chats.lock().unwrap().push(2);
        assert!(flusher.flush().await.is_err());
        assert_eq!(store.written.lock().unwrap().len(), 1);
        assert_eq!(counters.live(), 1);

        store.failing_chats.lock().unwrap().clear();
        assert_eq!(flusher.flush().await.unwrap(), 1);
        assert_eq!(store.written.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn counts_arriving_after_a_failure_merge_with_the_returned_delta() {
        let (store, counters, flusher) = setup();
        store.failing_chats.lock().unwrap().push(1);
        observe(&counters, 1, "2026-12-20");
        assert!(flusher.flush().await.is_err());
        observe(&counters, 1, "2026-12-20");
        store.failing_chats.lock().unwrap().clear();
        flusher.flush().await.unwrap();
        assert_eq!(store.written.lock().unwrap()[0].2, 2);
    }

    #[tokio::test]
    async fn a_crowded_counter_is_flushed_early_and_a_quiet_one_is_left_alone() {
        let (store, counters, flusher) = setup();
        for chat in 0..10 {
            observe(&counters, chat, "2026-12-20");
        }
        flusher.flush_if_crowded().await;
        assert!(store.written.lock().unwrap().is_empty());
        assert_eq!(counters.live(), 10);

        for chat in 0..=(MAX_LIVE_DELTAS as i64) {
            observe(&counters, chat, "2026-12-20");
        }
        flusher.flush_if_crowded().await;
        assert_eq!(counters.live(), 0);
        assert!(store.written.lock().unwrap().len() > MAX_LIVE_DELTAS);
    }

    #[tokio::test]
    async fn the_loop_flushes_on_its_interval_and_stops_when_cancelled() {
        let store = Arc::new(FakeStore::default());
        let counters = Arc::new(Counters::default());
        let flusher = Arc::new(
            Flusher::with_store(store.clone(), counters.clone())
                .with_interval(Duration::from_millis(20)),
        );
        let cancel = CancellationToken::new();
        let task = tokio::spawn(flusher.clone().run(cancel.clone()));
        observe(&counters, 1, "2026-12-20");
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(store.written.lock().unwrap().len(), 1);
        cancel.cancel();
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        observe(&counters, 1, "2026-12-20");
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(store.written.lock().unwrap().len(), 1);
        assert_eq!(flusher.flush().await.unwrap(), 1);
    }
}
