use super::*;

fn directory() -> ChatDirectory {
    ChatDirectory::new([
        (-1001234567890, Some("Example_Group".to_string())),
        (-1009999999999, None),
        (-55, Some(String::new())),
        (-77, Some("@at_name".to_string())),
    ])
}

#[test]
fn a_public_link_resolves_by_username_ignoring_case_and_at() {
    let d = directory();
    let link = TmeMessage::Public {
        username: "example_group".into(),
        msg_id: 12,
    };
    assert_eq!(d.resolve(&link), Some((-1001234567890, 12)));
    let at = TmeMessage::Public {
        username: "at_name".into(),
        msg_id: 1,
    };
    assert_eq!(d.resolve(&at), Some((-77, 1)));
}

#[test]
fn a_private_link_resolves_through_the_marked_chat_id() {
    let d = directory();
    let link = TmeMessage::Private {
        channel: 1234567890,
        msg_id: 3,
    };
    assert_eq!(d.resolve(&link), Some((-1001234567890, 3)));
    let unknown = TmeMessage::Private {
        channel: 5,
        msg_id: 3,
    };
    assert_eq!(d.resolve(&unknown), None);
}

#[test]
fn a_chat_not_in_the_archive_does_not_resolve() {
    let d = directory();
    assert_eq!(
        d.resolve(&TmeMessage::Public {
            username: "stranger".into(),
            msg_id: 1
        }),
        None
    );
    assert_eq!(
        d.resolve(&TmeMessage::Public {
            username: String::new(),
            msg_id: 1
        }),
        None
    );
}

#[test]
fn the_shared_directory_starts_empty() {
    assert!(
        SharedDirectory::default()
            .snapshot()
            .resolve(&TmeMessage::Public {
                username: "x".into(),
                msg_id: 1
            })
            .is_none()
    );
}
