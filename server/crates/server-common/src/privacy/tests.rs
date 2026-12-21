use async_trait::async_trait;
use pretty_assertions::assert_eq;

use super::*;

struct Fake {
    local_only: bool,
    fail: bool,
}

#[async_trait]
impl LocalOnlyLookup for Fake {
    async fn any_local_only(&self, _chat_ids: &[i64]) -> Result<bool> {
        if self.fail {
            Err(CommonError::Llm("database down".into()))
        } else {
            Ok(self.local_only)
        }
    }

    async fn any_local_only_anywhere(&self) -> Result<bool> {
        if self.fail {
            Err(CommonError::Llm("database down".into()))
        } else {
            Ok(self.local_only)
        }
    }
}

const OPEN: Fake = Fake {
    local_only: false,
    fail: false,
};
const PRIVATE: Fake = Fake {
    local_only: true,
    fail: false,
};
const BROKEN: Fake = Fake {
    local_only: false,
    fail: true,
};

const WITH_LOCAL: bool = true;
const CLOUD_ONLY: bool = false;

const ALL: [ModelAlias; 4] = [
    ModelAlias::LocalSmall,
    ModelAlias::Smart,
    ModelAlias::SmartLocal,
    ModelAlias::Small,
];

async fn alias(
    requested: ModelAlias,
    scope: &Scope,
    lookup: &Fake,
    local_model: bool,
) -> Result<ModelAlias> {
    check_for(local_model, requested, scope, lookup)
        .await
        .map(CheckedAlias::alias)
}

#[tokio::test]
async fn with_a_local_model_a_local_alias_stays_local_without_asking_anyone() {
    for requested in [ModelAlias::LocalSmall, ModelAlias::SmartLocal] {
        let checked = alias(requested, &Scope::Chats(vec![1]), &BROKEN, WITH_LOCAL)
            .await
            .unwrap();
        assert_eq!(checked, requested);
    }
}

#[tokio::test]
async fn a_cloud_alias_stands_when_no_chat_is_local_only() {
    for local_model in [WITH_LOCAL, CLOUD_ONLY] {
        for scope in [Scope::Chats(vec![1, 2]), Scope::AllChats] {
            assert_eq!(
                alias(ModelAlias::Smart, &scope, &OPEN, local_model)
                    .await
                    .unwrap(),
                ModelAlias::Smart
            );
            assert_eq!(
                alias(ModelAlias::Small, &scope, &OPEN, local_model)
                    .await
                    .unwrap(),
                ModelAlias::Small
            );
        }
    }
}

#[tokio::test]
async fn with_a_local_model_a_local_only_chat_turns_every_alias_local_of_the_same_size() {
    for scope in [Scope::Chats(vec![1]), Scope::AllChats] {
        let pairs = [
            (ModelAlias::Smart, ModelAlias::SmartLocal),
            (ModelAlias::Small, ModelAlias::LocalSmall),
        ];
        for (requested, expected) in pairs {
            assert_eq!(
                alias(requested, &scope, &PRIVATE, WITH_LOCAL)
                    .await
                    .unwrap(),
                expected
            );
        }
    }
}

#[tokio::test]
async fn without_a_local_model_a_local_only_chat_reaches_no_model_at_all() {
    for requested in ALL {
        for scope in [Scope::Chats(vec![1]), Scope::AllChats] {
            let error = alias(requested, &scope, &PRIVATE, CLOUD_ONLY)
                .await
                .unwrap_err();
            assert!(
                matches!(error, CommonError::LocalModelUnavailable),
                "{requested:?}: {error}"
            );
        }
    }
}

#[tokio::test]
async fn without_a_local_model_an_open_task_asking_for_local_goes_to_its_cloud_twin() {
    let scope = Scope::Chats(vec![1]);
    assert_eq!(
        alias(ModelAlias::LocalSmall, &scope, &OPEN, CLOUD_ONLY)
            .await
            .unwrap(),
        ModelAlias::Small
    );
    assert_eq!(
        alias(ModelAlias::SmartLocal, &scope, &OPEN, CLOUD_ONLY)
            .await
            .unwrap(),
        ModelAlias::Smart
    );
}

#[tokio::test]
async fn no_combination_sends_a_local_only_chat_to_a_cloud_alias() {
    for requested in ALL {
        for local_model in [WITH_LOCAL, CLOUD_ONLY] {
            for scope in [Scope::Chats(vec![1]), Scope::AllChats] {
                if let Ok(chosen) = alias(requested, &scope, &PRIVATE, local_model).await {
                    assert!(
                        chosen.is_local(),
                        "{requested:?} with local_model={local_model} gave {chosen:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn an_empty_chat_scope_is_refused_as_ambiguous() {
    for local_model in [WITH_LOCAL, CLOUD_ONLY] {
        let error = alias(ModelAlias::Smart, &Scope::Chats(vec![]), &OPEN, local_model)
            .await
            .unwrap_err();
        assert!(matches!(error, CommonError::Privacy(_)));
    }
}

#[tokio::test]
async fn a_failed_lookup_refuses_the_call() {
    for local_model in [WITH_LOCAL, CLOUD_ONLY] {
        for scope in [Scope::Chats(vec![1]), Scope::AllChats] {
            let error = alias(ModelAlias::Smart, &scope, &BROKEN, local_model)
                .await
                .unwrap_err();
            assert!(
                matches!(&error, CommonError::Privacy(reason) if reason.contains("lookup failed")),
                "{error}"
            );
        }
    }
    let error = alias(
        ModelAlias::LocalSmall,
        &Scope::Chats(vec![1]),
        &BROKEN,
        CLOUD_ONLY,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(error, CommonError::Privacy(_)),
        "without a local model a local alias needs the lookup too"
    );
}

#[test]
fn a_task_without_chat_data_keeps_a_cloud_alias() {
    assert_eq!(
        CheckedAlias::without_chat_data(ModelAlias::Smart).alias(),
        ModelAlias::Smart
    );
    assert_eq!(
        CheckedAlias::without_chat_data(ModelAlias::Small).alias(),
        ModelAlias::Small
    );
}

#[test]
fn aliases_have_stable_names_and_locality() {
    assert_eq!(ModelAlias::LocalSmall.as_str(), "local-small");
    assert_eq!(ModelAlias::Smart.as_str(), "smart");
    assert_eq!(ModelAlias::SmartLocal.as_str(), "smart-local");
    assert_eq!(ModelAlias::Small.as_str(), "small");
    assert!(ModelAlias::LocalSmall.is_local());
    assert!(ModelAlias::SmartLocal.is_local());
    assert!(!ModelAlias::Smart.is_local());
    assert!(!ModelAlias::Small.is_local());
    assert_eq!(
        serde_json::to_value(ModelAlias::SmartLocal).unwrap(),
        "smart-local"
    );
    assert_eq!(serde_json::to_value(ModelAlias::Small).unwrap(), "small");
}

#[tokio::test]
async fn a_refused_cloud_alias_steps_down_to_its_local_twin_or_to_the_small_chain() {
    let scope = Scope::AllChats;
    let smart = check_for(CLOUD_ONLY, ModelAlias::Smart, &scope, &OPEN)
        .await
        .unwrap();
    assert_eq!(
        smart.degraded_for(WITH_LOCAL).map(CheckedAlias::alias),
        Some(ModelAlias::SmartLocal)
    );
    assert_eq!(
        smart.degraded_for(CLOUD_ONLY).map(CheckedAlias::alias),
        Some(ModelAlias::Small)
    );
    let small = check_for(CLOUD_ONLY, ModelAlias::Small, &scope, &OPEN)
        .await
        .unwrap();
    assert_eq!(
        small.degraded_for(WITH_LOCAL).map(CheckedAlias::alias),
        Some(ModelAlias::LocalSmall)
    );
    assert!(small.degraded_for(CLOUD_ONLY).is_none());
}

#[tokio::test]
async fn a_local_alias_has_nothing_to_step_down_to() {
    let local = check_for(
        WITH_LOCAL,
        ModelAlias::SmartLocal,
        &Scope::AllChats,
        &BROKEN,
    )
    .await
    .unwrap();
    assert!(local.degraded_for(WITH_LOCAL).is_none());
    assert!(local.degraded_for(CLOUD_ONLY).is_none());
}

#[test]
fn an_alias_is_known_by_the_name_litellm_serves_it_under() {
    for alias in ALL {
        assert_eq!(ModelAlias::from_name(alias.as_str()), Some(alias));
    }
    assert_eq!(ModelAlias::from_name("smart-groq"), None);
}
