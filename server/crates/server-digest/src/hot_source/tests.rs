use super::Kind;

#[test]
fn every_kind_survives_its_stored_id() {
    for kind in [
        Kind::Thread {
            chat_id: -1001234,
            thread_id: 77,
        },
        Kind::Cluster { cluster_id: 9 },
        Kind::Topic { topic_id: 3 },
    ] {
        assert_eq!(Kind::parse(kind.item_type(), &kind.item_id()), Some(kind));
    }
}

#[test]
fn ids_that_do_not_parse_are_dropped() {
    assert_eq!(Kind::parse("thread", "no-colon"), None);
    assert_eq!(Kind::parse("thread", "a:b"), None);
    assert_eq!(Kind::parse("dup_cluster", "x"), None);
    assert_eq!(Kind::parse("galaxy", "1"), None);
}
