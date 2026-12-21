//! What `compose.yaml` runs, as `hdctl doctor` needs to know it. A test reads `compose.yaml`
//! and fails when this table and the file disagree.

pub(crate) struct ServiceSpec {
    pub(crate) name: &'static str,
    pub(crate) profile: &'static str,
    /// The port of its `/healthz` inside the container.
    pub(crate) http_port: Option<u16>,
    pub(crate) health_path: &'static str,
    pub(crate) ready_path: Option<&'static str>,
    /// The port published on the host.
    pub(crate) published: Option<u16>,
    /// On a network the control API and the agent share, so a container there can ask it.
    pub(crate) on_core: bool,
}

const fn web(name: &'static str, profile: &'static str) -> ServiceSpec {
    ServiceSpec {
        name,
        profile,
        http_port: Some(8080),
        health_path: "/healthz",
        ready_path: Some("/readyz"),
        published: None,
        on_core: true,
    }
}

const fn bare(name: &'static str, profile: &'static str, on_core: bool) -> ServiceSpec {
    ServiceSpec {
        name,
        profile,
        http_port: None,
        health_path: "",
        ready_path: None,
        published: None,
        on_core,
    }
}

pub(crate) const SERVICES: &[ServiceSpec] = &[
    bare("nats", "core", true),
    bare("postgres", "core", true),
    bare("valkey", "core", true),
    ServiceSpec {
        published: Some(8080),
        ..web("control-api", "core")
    },
    web("collector", "core"),
    web("indexer", "core"),
    web("bot", "core"),
    bare("ollama", "local-llm", true),
    ServiceSpec {
        http_port: Some(4000),
        health_path: "/health/liveliness",
        ready_path: Some("/health/readiness"),
        ..web("litellm", "ai")
    },
    ServiceSpec {
        published: Some(8090),
        ..web("agent", "ai")
    },
    web("enricher", "ai"),
    web("analytics", "ai"),
    web("transcriber", "media"),
    web("vision", "media"),
    ServiceSpec {
        on_core: false,
        ..web("linker", "media")
    },
    bare("docker-proxy", "ops", false),
    ServiceSpec {
        published: Some(3001),
        ..bare("uptime-kuma", "ops", true)
    },
    ServiceSpec {
        published: Some(8888),
        ..bare("dozzle", "ops", false)
    },
];

pub(crate) fn parse_profiles(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|profile| !profile.is_empty())
        .map(str::to_string)
        .collect()
}

/// The services the chosen profiles start.
pub(crate) fn expected(profiles: &[String]) -> Vec<&'static ServiceSpec> {
    SERVICES
        .iter()
        .filter(|service| profiles.iter().any(|profile| profile == service.profile))
        .collect()
}

pub(crate) fn has_profile(profiles: &[String], wanted: &str) -> bool {
    profiles.iter().any(|profile| profile == wanted)
}

#[cfg(test)]
mod tests;
