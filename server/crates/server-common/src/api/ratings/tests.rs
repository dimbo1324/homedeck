use proptest::prelude::*;
use serde_json::json;

use super::*;

fn any_rating() -> impl Strategy<Value = Option<Rating>> {
    prop_oneof![
        Just(None::<Rating>),
        Just(Some(Rating::Up)),
        Just(Some(Rating::Down))
    ]
}

fn any_action() -> impl Strategy<Value = RateAction> {
    prop_oneof![
        Just(RateAction::Up),
        Just(RateAction::Down),
        Just(RateAction::Withdraw)
    ]
}

#[test]
fn a_press_sets_changes_or_withdraws_the_rating() {
    let table = [
        (None, RateAction::Up, Some(Rating::Up)),
        (None, RateAction::Down, Some(Rating::Down)),
        (None, RateAction::Withdraw, None),
        (Some(Rating::Up), RateAction::Up, None),
        (Some(Rating::Up), RateAction::Down, Some(Rating::Down)),
        (Some(Rating::Up), RateAction::Withdraw, None),
        (Some(Rating::Down), RateAction::Down, None),
        (Some(Rating::Down), RateAction::Up, Some(Rating::Up)),
        (Some(Rating::Down), RateAction::Withdraw, None),
    ];
    for (current, action, expected) in table {
        assert_eq!(action.apply(current), expected, "{current:?} {action:?}");
    }
}

proptest! {
    #[test]
    fn pressing_a_button_again_always_undoes_its_own_effect(current in any_rating()) {
        for action in [RateAction::Up, RateAction::Down] {
            let once = action.apply(current);
            prop_assert_ne!(action.apply(once), once);
        }
    }

    #[test]
    fn withdrawing_always_ends_without_a_rating(current in any_rating()) {
        prop_assert_eq!(RateAction::Withdraw.apply(current), None);
    }

    #[test]
    fn an_action_never_produces_the_opposite_of_what_was_pressed(current in any_rating(), action in any_action()) {
        match (action, action.apply(current)) {
            (RateAction::Up, Some(rating)) => prop_assert_eq!(rating, Rating::Up),
            (RateAction::Down, Some(rating)) => prop_assert_eq!(rating, Rating::Down),
            (RateAction::Withdraw, Some(_)) => prop_assert!(false),
            _ => {}
        }
    }
}

#[test]
fn stored_values_round_trip_and_nothing_else_is_a_rating() {
    for rating in [Rating::Up, Rating::Down] {
        assert_eq!(Rating::from_stored(rating.stored()), Some(rating));
        assert_eq!(Rating::parse(rating.as_str()), Some(rating));
    }
    for value in [0, 2, -2, i16::MAX] {
        assert_eq!(Rating::from_stored(value), None);
    }
    assert_eq!(Rating::parse("none"), None);
}

#[test]
fn the_wire_names_are_up_down_and_none() {
    let request: RateRequest = serde_json::from_value(json!({ "rating": "none" })).unwrap();
    assert_eq!(request.rating, RateAction::Withdraw);
    let request: RateRequest = serde_json::from_value(json!({ "rating": "up" })).unwrap();
    assert_eq!(request.rating, RateAction::Up);
    assert!(serde_json::from_value::<RateRequest>(json!({ "rating": "meh" })).is_err());
    assert_eq!(RateAction::parse("none"), Some(RateAction::Withdraw));
    assert_eq!(RateAction::parse("sideways"), None);
    let reply = RateResponse {
        answer_id: 7,
        rating: Some(Rating::Down),
    };
    assert_eq!(
        serde_json::to_value(reply).unwrap(),
        json!({ "answer_id": 7, "rating": "down" })
    );
    let withdrawn = RateResponse {
        answer_id: 7,
        rating: None,
    };
    assert_eq!(
        serde_json::to_value(withdrawn).unwrap(),
        json!({ "answer_id": 7, "rating": null })
    );
}
