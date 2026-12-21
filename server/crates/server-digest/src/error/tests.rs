use server_common::CommonError;

use super::DigestError;

#[test]
fn what_may_succeed_later_is_transient() {
    assert!(DigestError::Llm("x".into()).is_transient());
    assert!(DigestError::Bus("x".into()).is_transient());
    assert!(DigestError::Privacy("x".into()).is_transient());
    assert!(DigestError::Database(sqlx::Error::PoolTimedOut).is_transient());
}

#[test]
fn a_reason_is_a_fixed_word_that_quotes_nothing() {
    assert_eq!(
        DigestError::Llm("a private title".into()).reason(),
        "model_gateway"
    );
    assert_eq!(
        DigestError::Invalid("a private title".into()).reason(),
        "invalid_request"
    );
    assert_eq!(DigestError::NothingToReport.reason(), "nothing_to_report");
    assert_eq!(
        DigestError::Database(sqlx::Error::PoolTimedOut).reason(),
        "database"
    );
}

#[test]
fn what_will_never_succeed_is_not() {
    assert!(!DigestError::NotFound(1).is_transient());
    assert!(!DigestError::Invalid("x".into()).is_transient());
    assert!(!DigestError::NothingToReport.is_transient());
    assert!(!DigestError::Corrupt("x".into()).is_transient());
}

#[test]
fn common_errors_map_to_their_kind() {
    assert!(matches!(
        DigestError::from(CommonError::Llm("m".into())),
        DigestError::Llm(_)
    ));
    assert!(matches!(
        DigestError::from(CommonError::Privacy("m".into())),
        DigestError::Privacy(_)
    ));
    assert!(matches!(
        DigestError::from(CommonError::Bus("m".into())),
        DigestError::Bus(_)
    ));
    assert!(matches!(
        DigestError::from(CommonError::Request {
            subject: "s".into(),
            reason: "r".into()
        }),
        DigestError::Bus(_)
    ));
    assert!(matches!(
        DigestError::from(CommonError::Config("c".into())),
        DigestError::Invalid(_)
    ));
}

#[test]
fn a_refused_paid_call_is_a_model_gateway_failure_with_the_reason() {
    let refusal = server_common::spending::Refusal::CountUnreadable {
        alias: "smart".into(),
    };
    let error = DigestError::from(CommonError::Spending(refusal));
    assert!(matches!(&error, DigestError::Llm(reason) if reason.contains("could not be read")));
}
