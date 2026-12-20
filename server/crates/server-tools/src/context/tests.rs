use super::*;

#[test]
fn full_access_allows_every_chat_and_names_no_ids() {
    assert!(Access::All.allows(5));
    assert_eq!(Access::All.ids(), None);
}

#[test]
fn limited_access_allows_only_its_chats() {
    let access = Access::Only(vec![1, 2]);
    assert!(access.allows(1));
    assert!(!access.allows(3));
    assert_eq!(access.ids(), Some(&[1, 2][..]));
}

#[test]
fn narrowing_full_access_to_a_list_gives_that_list_sorted_and_unique() {
    match Access::All.narrow(vec![3, 1, 3]) {
        Access::Only(ids) => assert_eq!(ids, [1, 3]),
        Access::All => panic!("expected a list"),
    }
}

#[test]
fn narrowing_limited_access_never_widens_it() {
    match Access::Only(vec![1, 2]).narrow(vec![2, 3]) {
        Access::Only(ids) => assert_eq!(ids, [2]),
        Access::All => panic!("expected a list"),
    }
    match Access::Only(vec![1]).narrow(vec![5]) {
        Access::Only(ids) => assert!(ids.is_empty()),
        Access::All => panic!("expected a list"),
    }
}

#[test]
fn a_marker_is_the_citation_form() {
    assert_eq!(marker(-1001, 5), "[c:-1001:5]");
}
