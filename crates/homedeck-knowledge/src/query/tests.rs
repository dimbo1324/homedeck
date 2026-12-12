use super::*;

fn text(key: &str) -> Expr {
    Expr::Text(key.to_string())
}

fn not(inner: Expr) -> Expr {
    Expr::Not(Box::new(inner))
}

fn filter(name: FilterName, value: &str, position: usize) -> Expr {
    Expr::Filter {
        name,
        value: value.to_string(),
        position: Some(position),
    }
}

#[test]
fn the_parser_accepts_every_documented_form() {
    for (query, expected) in [
        ("bank account", vec![text("bank"), text("account")]),
        ("\"residence permit\"", vec![text("residence permit")]),
        ("bank -wine", vec![text("bank"), not(text("wine"))]),
        (
            "bank -\"red wine\"",
            vec![text("bank"), not(text("red wine"))],
        ),
        (
            "BROU OR Ita\u{fa}",
            vec![Expr::Or(vec![text("brou"), text("itau")])],
        ),
        (
            "brou|santander",
            vec![Expr::Or(vec![text("brou"), text("santander")])],
        ),
        (
            "fee (brou OR santander)",
            vec![text("fee"), Expr::Or(vec![text("brou"), text("santander")])],
        ),
        (
            "bank chat:banks -from:555000111",
            vec![
                text("bank"),
                filter(FilterName::Chat, "banks", 6),
                not(filter(FilterName::From, "555000111", 18)),
            ],
        ),
        (
            "period:\"last week\" len:>200",
            vec![
                filter(FilterName::Period, "last week", 1),
                filter(FilterName::Len, ">200", 20),
            ],
        ),
        ("topic:banks", vec![filter(FilterName::Topic, "banks", 1)]),
        ("lang:ru", vec![filter(FilterName::Lang, "ru", 1)]),
        (
            "or 10:30 - --",
            vec![text("or"), text("10:30"), text("-"), text("--")],
        ),
        (
            "https://example.com/a?b=c",
            vec![text("https://example.com/a?b=c")],
        ),
        ("", vec![]),
        ("   ", vec![]),
    ] {
        let parsed = Query::parse(query).unwrap_or_else(|error| panic!("{query}: {error}"));
        assert_eq!(parsed.terms, expected, "{query}");
    }
}

#[test]
fn a_parse_error_reports_its_position() {
    for (query, message, position) in [
        ("account \"bank", "the closing quote is missing", 9),
        ("bank OR", "a word is missing here", 8),
        ("OR bank", "a word is missing here", 1),
        ("bank OR OR fee", "a word is missing here", 9),
        ("(bank", "the closing bracket is missing", 1),
        ("bank)", "a closing bracket without an opening one", 5),
        ("()", "a word is missing here", 2),
        ("\"\"", "there is nothing to look for", 1),
        ("bank chat:", "'chat:' needs a value", 6),
    ] {
        let error = Query::parse(query).expect_err(query);
        assert_eq!(error, QueryError::new(message, Some(position)), "{query}");
        assert!(
            error
                .to_string()
                .ends_with(&format!("(character {position})"))
        );
    }
}

#[test]
fn a_query_without_bounds_is_refused_instead_of_overflowing() {
    assert!(Query::parse(&"a".repeat(MAX_QUERY_CHARS + 1)).is_err());
    assert!(Query::parse(&"a ".repeat(MAX_TERMS + 1)).is_err());
    let nested = format!(
        "{}a{}",
        "(".repeat(MAX_DEPTH + 1),
        ")".repeat(MAX_DEPTH + 1)
    );
    assert!(Query::parse(&nested).is_err());
}
