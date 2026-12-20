use async_trait::async_trait;

use super::*;

struct Fake {
    local_only: bool,
    fail: bool,
}

#[async_trait]
impl LocalOnlyLookup for Fake {
    async fn any_local_only(&self, _chat_ids: &[i64]) -> Result<bool> {
        if self.fail { Err(CommonError::Llm("database down".into())) } else { Ok(self.local_only) }
    }

    async fn any_local_only_anywhere(&self) -> Result<bool> {
        if self.fail { Err(CommonError::Llm("database down".into())) } else { Ok(self.local_only) }
    }
}

const OPEN: Fake = Fake { local_only: false, fail: false };
const PRIVATE: Fake = Fake { local_only: true, fail: false };
const BROKEN: Fake = Fake { local_only: false, fail: true };

#[tokio::test]
async fn a_local_alias_stays_local_without_asking_anyone() {
    for alias in [ModelAlias::LocalSmall, ModelAlias::SmartLocal] {
        let checked = check(alias, &Scope::Chats(vec![1]), &BROKEN).await.unwrap();
        assert_eq!(checked.alias(), alias);
    }
}

#[tokio::test]
async fn the_cloud_alias_stands_when_no_chat_is_local_only() {
    let checked = check(ModelAlias::Smart, &Scope::Chats(vec![1, 2]), &OPEN).await.unwrap();
    assert_eq!(checked.alias(), ModelAlias::Smart);
    assert_eq!(checked.as_str(), "smart");
    let all = check(ModelAlias::Smart, &Scope::AllChats, &OPEN).await.unwrap();
    assert_eq!(all.alias(), ModelAlias::Smart);
}

#[tokio::test]
async fn a_local_only_chat_turns_the_cloud_alias_local() {
    let checked = check(ModelAlias::Smart, &Scope::Chats(vec![1]), &PRIVATE).await.unwrap();
    assert_eq!(checked.alias(), ModelAlias::SmartLocal);
    assert_eq!(checked.as_str(), "smart-local");
    let all = check(ModelAlias::Smart, &Scope::AllChats, &PRIVATE).await.unwrap();
    assert_eq!(all.alias(), ModelAlias::SmartLocal);
}

#[tokio::test]
async fn an_empty_chat_scope_is_refused_as_ambiguous() {
    let error = check(ModelAlias::Smart, &Scope::Chats(vec![]), &OPEN).await.unwrap_err();
    assert!(matches!(error, CommonError::Privacy(_)));
}

#[tokio::test]
async fn a_failed_lookup_refuses_the_call() {
    for scope in [Scope::Chats(vec![1]), Scope::AllChats] {
        let error = check(ModelAlias::Smart, &scope, &BROKEN).await.unwrap_err();
        assert!(matches!(&error, CommonError::Privacy(reason) if reason.contains("lookup failed")), "{error}");
    }
}

#[test]
fn a_task_without_chat_data_keeps_the_requested_alias() {
    assert_eq!(CheckedAlias::without_chat_data(ModelAlias::Smart).alias(), ModelAlias::Smart);
}

#[test]
fn aliases_have_stable_names_and_locality() {
    assert_eq!(ModelAlias::LocalSmall.as_str(), "local-small");
    assert_eq!(ModelAlias::Smart.as_str(), "smart");
    assert_eq!(ModelAlias::SmartLocal.as_str(), "smart-local");
    assert!(ModelAlias::LocalSmall.is_local());
    assert!(ModelAlias::SmartLocal.is_local());
    assert!(!ModelAlias::Smart.is_local());
    assert_eq!(serde_json::to_value(ModelAlias::SmartLocal).unwrap(), "smart-local");
}
