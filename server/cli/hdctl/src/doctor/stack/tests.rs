use std::collections::BTreeMap;

use pretty_assertions::assert_eq;

use super::{SERVICES, expected, has_profile, parse_profiles};

const COMPOSE: &str = include_str!("../../../../../deploy/compose.yaml");

struct Declared {
    profile: Option<String>,
    published: Vec<u16>,
}

fn declared() -> BTreeMap<String, Declared> {
    let mut services = BTreeMap::new();
    let mut in_services = false;
    let mut current: Option<String> = None;
    for line in COMPOSE.lines() {
        if !line.starts_with(' ') && !line.is_empty() && !line.starts_with('#') {
            in_services = line.trim_end() == "services:";
            current = None;
            continue;
        }
        if !in_services {
            continue;
        }
        if let Some(name) = line
            .strip_prefix("  ")
            .filter(|rest| !rest.starts_with(' ') && !rest.starts_with('#'))
            .and_then(|rest| rest.strip_suffix(':'))
        {
            services.insert(
                name.to_string(),
                Declared {
                    profile: None,
                    published: Vec::new(),
                },
            );
            current = Some(name.to_string());
            continue;
        }
        let Some(entry) = current.as_ref().and_then(|name| services.get_mut(name)) else {
            continue;
        };
        let trimmed = line.trim();
        if let Some(list) = trimmed.strip_prefix("profiles: [") {
            entry.profile = list.strip_suffix(']').map(|name| name.trim().to_string());
        }
        if trimmed.starts_with("ports:") {
            for piece in trimmed.split('"').skip(1).step_by(2) {
                let parts: Vec<&str> = piece.split(':').collect();
                if parts.len() >= 3 {
                    entry
                        .published
                        .push(parts[parts.len() - 2].parse().expect("a port"));
                }
            }
        }
    }
    services
}

#[test]
fn the_table_names_exactly_the_services_compose_runs_with_their_profiles() {
    let declared = declared();
    let mut compose: Vec<(String, String)> = declared
        .iter()
        .filter(|(name, _)| name.as_str() != "models")
        .map(|(name, entry)| (name.clone(), entry.profile.clone().unwrap_or_default()))
        .collect();
    compose.sort();
    let mut table: Vec<(String, String)> = SERVICES
        .iter()
        .map(|service| (service.name.to_string(), service.profile.to_string()))
        .collect();
    table.sort();
    assert_eq!(table, compose);
}

#[test]
fn the_published_ports_are_the_ones_compose_publishes() {
    let declared = declared();
    for service in SERVICES {
        let published = declared[service.name].published.clone();
        assert_eq!(
            published,
            service.published.into_iter().collect::<Vec<u16>>(),
            "{}",
            service.name
        );
    }
}

#[test]
fn profiles_are_split_on_commas_and_blanks_dropped() {
    assert_eq!(parse_profiles("core, ai ,,media"), ["core", "ai", "media"]);
    assert!(parse_profiles("  ").is_empty());
}

#[test]
fn the_expected_services_follow_the_profiles() {
    let core: Vec<&str> = expected(&parse_profiles("core"))
        .iter()
        .map(|service| service.name)
        .collect();
    assert_eq!(
        core,
        [
            "nats",
            "postgres",
            "valkey",
            "control-api",
            "collector",
            "indexer",
            "bot"
        ]
    );
    let ai = expected(&parse_profiles("core,ai"));
    assert!(ai.iter().any(|service| service.name == "litellm"));
    assert!(!ai.iter().any(|service| service.name == "transcriber"));
    assert!(expected(&[]).is_empty());
    assert!(has_profile(&parse_profiles("core,ops"), "ops"));
    assert!(!has_profile(&parse_profiles("core"), "ops"));
}

#[test]
fn a_web_service_has_a_health_path_and_a_bare_one_does_not() {
    for service in SERVICES {
        assert_eq!(
            service.http_port.is_some(),
            !service.health_path.is_empty(),
            "{}",
            service.name
        );
        assert_eq!(
            service.http_port.is_some(),
            service.ready_path.is_some(),
            "{}",
            service.name
        );
    }
}
