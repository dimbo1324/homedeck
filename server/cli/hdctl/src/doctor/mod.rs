//! `hdctl doctor` (Q73 item 4): looks at Docker, the secrets, the model files, the disks, the
//! ports, the API token, every service and the clock, and says what to fix. It needs nothing
//! the stack provides, so it runs before the API token is resolved: a missing token is one
//! finding among the others.

mod access;
mod clock;
mod disk;
mod docker;
mod docker_api;
mod finding;
mod model_calls;
mod models;
mod ports;
mod render;
pub(crate) mod secrets;
mod services;
mod setup;
mod stack;

use jiff::Timestamp;

use self::docker_api::Endpoint;
use self::finding::{Finding, sorted, summarize};
use self::stack::{ServiceSpec, expected, has_profile, parse_profiles};
use crate::args::{Cli, DoctorArgs};
use crate::error::CliError;
use crate::layout::{Layout, Mode};

const DEFAULT_PROJECT: &str = "homedeck-server";

pub(crate) struct Inputs<'a> {
    pub(crate) api_url: &'a str,
    pub(crate) agent_url: &'a str,
    pub(crate) token: Result<String, String>,
    pub(crate) models: bool,
}

fn no_docker_address(mode: Mode) -> &'static str {
    match mode {
        Mode::Container => {
            "DOCKER_PROXY_URL is not set: the Docker socket proxy belongs to the ops profile"
        }
        Mode::Host => {
            "DOCKER_HOST names an address this tool cannot read (tcp://, unix:// and npipe:// are understood)"
        }
    }
}

pub(crate) async fn collect(layout: &Layout, inputs: Inputs<'_>) -> Vec<Finding> {
    let profiles = layout.value("COMPOSE_PROFILES").map(parse_profiles);
    let wanted: Option<Vec<&'static ServiceSpec>> = profiles.as_deref().map(expected);
    let wanted = wanted.as_deref();
    let has = |profile: &str| {
        profiles
            .as_deref()
            .is_some_and(|profiles| has_profile(profiles, profile))
    };
    let (ai_on, media_on) = (has("ai"), has("media"));

    let env = setup::gather_env(layout);
    let config = setup::gather_config(layout);
    let secret_facts = secrets::gather(layout);
    let model_files = models::gather(layout, media_on);

    let endpoint = Endpoint::resolve(&layout.vars, layout.mode == Mode::Container);
    let project = layout
        .value("COMPOSE_PROJECT_NAME")
        .unwrap_or(DEFAULT_PROJECT);
    let (docker_facts, disk_facts, service_facts, access_fact, clock_facts, call_facts) = tokio::join!(
        docker::gather(endpoint.as_ref(), project, no_docker_address(layout.mode)),
        disk::gather(layout),
        services::gather(layout, wanted, inputs.api_url, inputs.agent_url),
        access::gather(inputs.api_url, inputs.agent_url, inputs.token),
        clock::gather(layout.mode, inputs.api_url, &config),
        model_calls::gather(layout, inputs.models),
    );
    let docker_facts = match layout.mode {
        Mode::Container => docker::seen_from_container(docker_facts),
        Mode::Host => docker_facts,
    };
    let port_facts = ports::gather(layout, wanted.unwrap_or_default(), &docker_facts).await;

    let mut findings = Vec::new();
    findings.extend(docker::judge(&docker_facts, wanted));
    findings.extend(setup::judge_env(&env));
    findings.extend(setup::judge_config(&config));
    findings.extend(secrets::judge(&secret_facts, layout.mode, ai_on));
    findings.extend(models::judge(&model_files, ai_on));
    findings.extend(disk::judge(&disk_facts, &config.storage()));
    findings.extend(ports::judge(&port_facts));
    findings.extend(access::judge(&access_fact));
    findings.extend(services::judge(&service_facts));
    findings.extend(model_calls::judge(&call_facts));
    findings.extend(clock::judge(&clock_facts));
    sorted(findings)
}

pub(crate) async fn run(
    cli: &Cli,
    args: &DoctorArgs,
    token: Result<String, CliError>,
) -> Result<(), CliError> {
    let layout = Layout::from_process(args.deploy_dir.as_deref());
    let token = token
        .map_err(|error| error.to_string())
        .or_else(|reason| layout.read_secret_text("internal_token").ok_or(reason));
    let findings = collect(
        &layout,
        Inputs {
            api_url: &cli.api,
            agent_url: &cli.agent,
            token,
            models: args.models,
        },
    )
    .await;
    let at = Timestamp::now();
    let text = if cli.json {
        render::json(at, layout.mode, &findings)?
    } else {
        render::human(at, layout.mode, &findings)
    };
    println!("{text}");
    match summarize(&findings).problems {
        0 => Ok(()),
        1 => Err(CliError::other("the doctor found 1 problem")),
        count => Err(CliError::other(format!(
            "the doctor found {count} problems"
        ))),
    }
}

#[cfg(test)]
mod tests;
