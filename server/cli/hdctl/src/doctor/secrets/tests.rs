use pretty_assertions::assert_eq;

use super::{Kind, SECRETS, SecretFact, SecretState, gather, inspect, judge};
use crate::doctor::finding::{Finding, Status};
use crate::layout::{Layout, Mode, Vars};

const CLEAN: SecretState = SecretState::Read {
    empty: false,
    byte_order_mark: false,
    ends_with_whitespace: false,
};

fn every(state: SecretState) -> Vec<SecretFact> {
    SECRETS
        .iter()
        .map(|(name, kind)| SecretFact {
            name,
            kind: *kind,
            state,
        })
        .collect()
}

fn with(mut facts: Vec<SecretFact>, name: &str, state: SecretState) -> Vec<SecretFact> {
    for fact in &mut facts {
        if fact.name == name {
            fact.state = state;
        }
    }
    facts
}

fn find<'a>(findings: &'a [Finding], title: &str) -> &'a Finding {
    findings
        .iter()
        .find(|finding| finding.title == title)
        .unwrap_or_else(|| panic!("{title} in {findings:?}"))
}

#[test]
fn bytes_are_judged_by_three_facts_and_nothing_else() {
    assert_eq!(inspect(b"abc123"), CLEAN);
    assert_eq!(
        inspect(b"abc123\n"),
        SecretState::Read {
            empty: false,
            byte_order_mark: false,
            ends_with_whitespace: true
        }
    );
    assert_eq!(
        inspect(b"abc123\r\n"),
        SecretState::Read {
            empty: false,
            byte_order_mark: false,
            ends_with_whitespace: true
        }
    );
    assert_eq!(
        inspect(&[0xEF, 0xBB, 0xBF, b'a']),
        SecretState::Read {
            empty: false,
            byte_order_mark: true,
            ends_with_whitespace: false
        }
    );
    assert_eq!(
        inspect(&[0xFF, 0xFE, b'a', 0]),
        SecretState::Read {
            empty: false,
            byte_order_mark: true,
            ends_with_whitespace: false
        }
    );
    for empty in [&b""[..], b"  \n", b"\r\n"] {
        assert_eq!(
            inspect(empty),
            SecretState::Read {
                empty: true,
                byte_order_mark: false,
                ends_with_whitespace: false
            },
            "{empty:?}"
        );
    }
}

#[test]
fn a_clean_set_is_one_ok_line() {
    let findings = judge(&every(CLEAN), Mode::Host, true);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].status, Status::Ok);
    assert_eq!(
        findings[0].detail,
        "13 present, filled, no line break or mark"
    );
}

#[test]
fn a_missing_empty_marked_or_newline_secret_is_named_with_its_fix() {
    let mut facts = every(CLEAN);
    facts = with(facts, "pg_password", SecretState::Missing);
    facts = with(
        facts,
        "bot_token",
        SecretState::Read {
            empty: true,
            byte_order_mark: false,
            ends_with_whitespace: false,
        },
    );
    facts = with(
        facts,
        "internal_token",
        SecretState::Read {
            empty: false,
            byte_order_mark: true,
            ends_with_whitespace: false,
        },
    );
    facts = with(
        facts,
        "mcp_token",
        SecretState::Read {
            empty: false,
            byte_order_mark: false,
            ends_with_whitespace: true,
        },
    );
    facts = with(facts, "tg_api_id", SecretState::Unreadable);
    let findings = judge(&facts, Mode::Host, true);
    assert_eq!(
        find(&findings, "Secret pg_password").status,
        Status::Problem
    );
    assert_eq!(
        find(&findings, "Secret bot_token").detail,
        "the file is empty"
    );
    assert!(
        find(&findings, "Secret bot_token")
            .fix
            .as_deref()
            .expect("a fix")
            .contains("paste your value")
    );
    assert_eq!(
        find(&findings, "Secret internal_token").status,
        Status::Problem
    );
    assert_eq!(find(&findings, "Secret mcp_token").status, Status::Warning);
    assert_eq!(find(&findings, "Secret tg_api_id").status, Status::Problem);
    assert_eq!(
        find(&findings, "Secret files").detail,
        "8 present, filled, no line break or mark"
    );
}

#[test]
fn provider_keys_may_be_empty_but_not_all_of_them_when_models_are_on() {
    let empty = SecretState::Read {
        empty: true,
        byte_order_mark: false,
        ends_with_whitespace: false,
    };
    let mut facts = every(CLEAN);
    for name in ["gemini_api_key", "groq_api_key", "openrouter_api_key"] {
        facts = with(facts, name, empty);
    }
    let one_left = judge(&facts, Mode::Host, true);
    assert!(
        one_left.iter().all(|finding| finding.status == Status::Ok),
        "{one_left:?}"
    );

    facts = with(facts, "mistral_api_key", SecretState::Missing);
    let none = judge(&facts, Mode::Host, true);
    assert_eq!(find(&none, "Model provider keys").status, Status::Problem);
    let ai_off = judge(&facts, Mode::Host, false);
    assert_eq!(find(&ai_off, "Model provider keys").status, Status::Ok);
}

#[test]
fn in_a_container_a_missing_file_is_not_mounted_and_not_a_problem() {
    let mut facts = every(SecretState::Missing);
    facts = with(facts, "internal_token", CLEAN);
    let findings = judge(&facts, Mode::Container, true);
    assert_eq!(findings.len(), 2);
    assert_eq!(
        findings[0].detail,
        "1 present, filled, no line break or mark"
    );
    assert_eq!(findings[1].status, Status::NotChecked);
    assert!(findings[1].detail.starts_with("12 are not mounted"));
}

#[test]
fn files_are_read_from_the_secrets_folder_and_their_content_never_reaches_a_finding() {
    let dir = tempfile::tempdir().expect("a directory");
    for (name, _) in SECRETS {
        std::fs::write(
            dir.path().join(format!("{name}.txt")),
            "hunter2-VERY-secret",
        )
        .expect("a file");
    }
    std::fs::write(dir.path().join("bot_token.txt"), "hunter2-VERY-secret\n").expect("a file");
    std::fs::write(dir.path().join("tg_api_id.txt"), "").expect("a file");
    std::fs::remove_file(dir.path().join("pg_password.txt")).expect("a removal");
    let layout = Layout {
        mode: Mode::Host,
        deploy_dir: None,
        dotenv: None,
        vars: Vars::new(),
        data_dir: None,
        secrets_dir: Some(dir.path().to_path_buf()),
        paths: None,
    };
    let facts = gather(&layout);
    let state = |name: &str| {
        facts
            .iter()
            .find(|fact| fact.name == name)
            .expect("a fact")
            .state
    };
    assert_eq!(state("pg_password"), SecretState::Missing);
    assert_eq!(state("litellm_key"), CLEAN);
    assert_eq!(
        state("bot_token"),
        SecretState::Read {
            empty: false,
            byte_order_mark: false,
            ends_with_whitespace: true
        }
    );
    let findings = judge(&facts, Mode::Host, true);
    let everything = serde_json::to_string(&findings).expect("json");
    assert!(!everything.contains("hunter2"), "{everything}");
    assert!(!everything.contains("VERY"), "{everything}");
    assert!(
        !everything.contains("19"),
        "the length of the content: {everything}"
    );
}

#[test]
fn a_layout_without_a_secrets_folder_has_every_file_missing() {
    let layout = Layout {
        mode: Mode::Host,
        deploy_dir: None,
        dotenv: None,
        vars: Vars::new(),
        data_dir: None,
        secrets_dir: None,
        paths: None,
    };
    assert!(
        gather(&layout)
            .iter()
            .all(|fact| fact.state == SecretState::Missing)
    );
}

#[test]
fn the_list_matches_the_secrets_compose_declares() {
    const COMPOSE: &str = include_str!("../../../../../deploy/compose.yaml");
    let declared: Vec<&str> = COMPOSE
        .lines()
        .skip_while(|line| *line != "secrets:")
        .skip(1)
        .take_while(|line| line.starts_with(' '))
        .filter_map(|line| {
            let rest = line.strip_prefix("  ")?;
            if rest.starts_with(' ') {
                return None;
            }
            rest.split(':').next()
        })
        .collect();
    let mut listed: Vec<&str> = SECRETS.iter().map(|(name, _)| *name).collect();
    let mut declared = declared;
    listed.sort_unstable();
    declared.sort_unstable();
    assert_eq!(listed, declared);
    assert!(SECRETS.iter().any(|(_, kind)| *kind == Kind::Owner));
}
