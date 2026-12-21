use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use pretty_assertions::assert_eq;

use super::*;
use crate::error::CommonError;
use crate::llm::{ChatMessage, ChatRequest};

#[derive(Default)]
struct Memory {
    usage: Mutex<Vec<UsageRecord>>,
    chain: Mutex<Vec<ChainRecord>>,
    broken: AtomicBool,
}

impl Memory {
    fn used(&self, day: &str, alias: &str) -> u64 {
        self.usage
            .lock()
            .unwrap()
            .iter()
            .filter(|record| record.day == day && record.alias == alias)
            .map(|record| record.tokens_in + record.tokens_out)
            .sum()
    }

    fn outcomes(&self) -> Vec<ChainOutcome> {
        self.chain
            .lock()
            .unwrap()
            .iter()
            .map(|record| record.outcome)
            .collect()
    }
}

#[async_trait]
impl SpendingLedger for Memory {
    async fn used_tokens(&self, day: &str, alias: &str) -> Result<u64> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(CommonError::Config("the ledger is down".into()));
        }
        Ok(self.used(day, alias))
    }

    async fn add_usage(&self, record: &UsageRecord) -> Result<()> {
        self.usage.lock().unwrap().push(record.clone());
        Ok(())
    }

    async fn note_chain(&self, record: &ChainRecord) -> Result<()> {
        self.chain.lock().unwrap().push(record.clone());
        Ok(())
    }
}

fn guard(config: SpendingConfig, zone: TimeZone) -> (Spending, Arc<Memory>) {
    let ledger = Arc::new(Memory::default());
    (Spending::new(config, zone, ledger.clone()), ledger)
}

fn paid_smart(limit: u64) -> SpendingConfig {
    SpendingConfig {
        paid_aliases: vec!["smart".into()],
        daily_tokens: limit,
        ..SpendingConfig::default()
    }
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn reply(tokens_in: u64, tokens_out: u64) -> ReplyFacts {
    ReplyFacts {
        model: "gemini-test".into(),
        tokens_in,
        tokens_out,
        estimated: false,
        fallbacks: 0,
    }
}

#[tokio::test]
async fn a_paid_alias_is_admitted_below_its_limit_and_refused_at_it() {
    let (spending, _) = guard(paid_smart(100), TimeZone::UTC);
    spending.admit(ModelAlias::Smart).await.unwrap();
    spending
        .record_reply(ModelAlias::Smart, &reply(60, 39))
        .await;
    spending.admit(ModelAlias::Smart).await.unwrap();
    spending.record_reply(ModelAlias::Smart, &reply(1, 0)).await;
    let refusal = spending.admit(ModelAlias::Smart).await.unwrap_err();
    assert_eq!(
        refusal,
        Refusal::LimitReached {
            alias: "smart".into(),
            used: 100,
            limit: 100
        }
    );
}

#[tokio::test]
async fn a_refusal_is_a_typed_common_error() {
    let (spending, _) = guard(paid_smart(1), TimeZone::UTC);
    spending.record_reply(ModelAlias::Smart, &reply(5, 5)).await;
    let error = CommonError::from(spending.admit(ModelAlias::Smart).await.unwrap_err());
    assert!(matches!(
        error,
        CommonError::Spending(Refusal::LimitReached { .. })
    ));
}

#[tokio::test]
async fn a_local_alias_is_never_limited() {
    let config = SpendingConfig {
        paid_aliases: vec!["smart".into()],
        daily_tokens: 1,
        ..SpendingConfig::default()
    };
    let (spending, ledger) = guard(config, TimeZone::UTC);
    for alias in [ModelAlias::LocalSmall, ModelAlias::SmartLocal] {
        spending.record_reply(alias, &reply(10_000, 10_000)).await;
        spending.admit(alias).await.unwrap();
    }
    ledger.broken.store(true, Ordering::SeqCst);
    spending.admit(ModelAlias::SmartLocal).await.unwrap();
}

#[tokio::test]
async fn an_alias_that_is_not_paid_or_has_no_limit_is_only_counted() {
    let (spending, ledger) = guard(paid_smart(0), TimeZone::UTC);
    spending
        .record_reply(ModelAlias::Smart, &reply(9_000, 9_000))
        .await;
    spending
        .record_reply(ModelAlias::Small, &reply(9_000, 9_000))
        .await;
    spending.admit(ModelAlias::Smart).await.unwrap();
    spending.admit(ModelAlias::Small).await.unwrap();
    let today = spending.day(Timestamp::now());
    assert_eq!(ledger.used(&today, "smart"), 18_000);
    assert_eq!(ledger.used(&today, "small"), 18_000);
}

#[tokio::test]
async fn a_new_day_in_the_zone_starts_the_count_over() {
    let montevideo = TimeZone::get("America/Montevideo").unwrap();
    let (spending, ledger) = guard(paid_smart(100), montevideo);
    ledger
        .add_usage(&UsageRecord {
            day: "2026-12-20".into(),
            alias: "smart".into(),
            model: String::new(),
            tokens_in: 100,
            tokens_out: 0,
            estimated: false,
        })
        .await
        .unwrap();
    let before_midnight = at("2026-12-21T02:59:59Z");
    let after_midnight = at("2026-12-21T03:00:00Z");
    assert_eq!(spending.day(before_midnight), "2026-12-20");
    assert_eq!(spending.day(after_midnight), "2026-12-21");
    assert!(
        spending
            .admit_at(ModelAlias::Smart, before_midnight)
            .await
            .is_err()
    );
    spending
        .admit_at(ModelAlias::Smart, after_midnight)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_utc_day_ignores_the_owner_s_clock() {
    let (spending, _) = guard(paid_smart(100), TimeZone::UTC);
    assert_eq!(spending.day(at("2026-12-21T02:59:59Z")), "2026-12-21");
    assert_eq!(spending.day(at("2026-12-20T23:59:59Z")), "2026-12-20");
}

#[tokio::test]
async fn a_count_that_cannot_be_read_refuses_a_limited_call_and_only_that() {
    let (spending, ledger) = guard(paid_smart(100), TimeZone::UTC);
    ledger.broken.store(true, Ordering::SeqCst);
    assert_eq!(
        spending.admit(ModelAlias::Smart).await.unwrap_err(),
        Refusal::CountUnreadable {
            alias: "smart".into()
        }
    );
    spending.admit(ModelAlias::Small).await.unwrap();
    spending.admit(ModelAlias::LocalSmall).await.unwrap();
    assert_eq!(ledger.outcomes(), vec![ChainOutcome::Refused]);
}

#[tokio::test]
async fn the_limit_reached_between_check_and_call_is_kept_and_the_next_call_is_refused() {
    let (spending, _) = guard(paid_smart(100), TimeZone::UTC);
    spending
        .record_reply(ModelAlias::Smart, &reply(90, 0))
        .await;
    spending.admit(ModelAlias::Smart).await.unwrap();
    spending.admit(ModelAlias::Smart).await.unwrap();
    spending
        .record_reply(ModelAlias::Smart, &reply(40, 10))
        .await;
    spending
        .record_reply(ModelAlias::Smart, &reply(40, 10))
        .await;
    let refusal = spending.admit(ModelAlias::Smart).await.unwrap_err();
    assert_eq!(
        refusal,
        Refusal::LimitReached {
            alias: "smart".into(),
            used: 190,
            limit: 100
        }
    );
}

#[tokio::test]
async fn concurrent_replies_are_all_counted() {
    let (spending, ledger) = guard(paid_smart(0), TimeZone::UTC);
    let mut tasks = Vec::new();
    for _ in 0..50 {
        let spending = spending.clone();
        tasks.push(tokio::spawn(async move {
            spending.record_reply(ModelAlias::Smart, &reply(3, 2)).await;
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(ledger.used(&spending.day(Timestamp::now()), "smart"), 250);
}

#[tokio::test]
async fn an_estimated_reply_is_marked_as_one() {
    let (spending, ledger) = guard(paid_smart(0), TimeZone::UTC);
    let mut facts = reply(7, 3);
    facts.estimated = true;
    spending.record_reply(ModelAlias::Smart, &facts).await;
    let usage = ledger.usage.lock().unwrap();
    assert!(usage[0].estimated);
    assert_eq!(usage[0].model, "gemini-test");
}

#[tokio::test]
async fn a_reply_after_enough_fallbacks_is_degraded_and_a_first_choice_is_clean() {
    let config = SpendingConfig {
        exhausted_after_fallbacks: 2,
        ..SpendingConfig::default()
    };
    let (spending, ledger) = guard(config, TimeZone::UTC);
    for fallbacks in [0, 1, 2, 3] {
        let mut facts = reply(1, 1);
        facts.fallbacks = fallbacks;
        spending.record_reply(ModelAlias::Small, &facts).await;
    }
    assert_eq!(
        ledger.outcomes(),
        vec![
            ChainOutcome::Clean,
            ChainOutcome::Clean,
            ChainOutcome::Degraded,
            ChainOutcome::Degraded
        ]
    );
}

#[tokio::test]
async fn only_a_429_or_a_5xx_says_the_chain_ran_out() {
    let (spending, ledger) = guard(SpendingConfig::default(), TimeZone::UTC);
    for status in [Some(400), Some(401), Some(404), None] {
        spending.record_failure(ModelAlias::Smart, status).await;
    }
    assert_eq!(ledger.outcomes(), vec![]);
    for status in [429, 500, 502, 503] {
        spending
            .record_failure(ModelAlias::Smart, Some(status))
            .await;
    }
    assert_eq!(ledger.outcomes(), vec![ChainOutcome::Exhausted; 4]);
}

#[tokio::test]
async fn a_local_model_has_no_chain_to_run_out() {
    let (spending, ledger) = guard(SpendingConfig::default(), TimeZone::UTC);
    spending
        .record_failure(ModelAlias::SmartLocal, Some(503))
        .await;
    spending
        .record_reply(ModelAlias::SmartLocal, &reply(1, 1))
        .await;
    assert_eq!(ledger.outcomes(), vec![]);
}

#[test]
fn an_estimate_rounds_up_and_counts_tool_definitions_and_calls() {
    let request = ChatRequest {
        messages: vec![ChatMessage::user("abcd")],
        tools: vec![serde_json::json!({ "type": "function" })],
        ..ChatRequest::default()
    };
    let tool_chars = serde_json::json!({ "type": "function" }).to_string().len();
    assert_eq!(
        estimate_prompt_tokens(&request),
        (4 + tool_chars).div_ceil(3) as u64
    );
    assert_eq!(estimate_completion_tokens(&ChatMessage::assistant("")), 0);
    assert_eq!(estimate_completion_tokens(&ChatMessage::assistant("a")), 1);
    assert_eq!(
        estimate_completion_tokens(&ChatMessage::assistant("абвгде")),
        2
    );
}
