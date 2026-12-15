//! `homedeck assistant`: a question about the Telegram archive, answered by a model through
//! the search tools. The `demo` profile stays on this computer; any other needs the integration
//! switched on, and a cloud one a key from `homedeck key --profile <id> set`.

use std::io::Write;

use homedeck_ai::chat::ChatProvider;
use homedeck_ai::profile::{ProviderKind, ProviderProfile};
use homedeck_assistant::store::sent_log::SentLog;
use homedeck_assistant::store::{conversations_path, sent_log_dir};
use homedeck_assistant::{
    Answer, AssistantSettings, ConversationStore, DemoProvider, Environment, Event, Question,
    answer, settings,
};
use homedeck_core::AppPaths;
use homedeck_knowledge::tools::KnowledgeToolBox;
use serde::Serialize;

use super::knowledge::{locate, updated_reader};
use crate::cli::{AssistantArgs, AssistantAskArgs, AssistantCommand};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

pub(crate) fn run(args: &AssistantArgs, format: Format) -> Result<Outcome> {
    match &args.command {
        AssistantCommand::Ask(args) => ask(args, format),
        AssistantCommand::Profiles => profiles(format),
    }
}

#[derive(Serialize)]
struct ProfileRow<'a> {
    id: &'a str,
    name: &'a str,
    kind: ProviderKind,
    model: &'a str,
    active: bool,
    cloud: bool,
    key_required: bool,
    key_stored: bool,
}

#[derive(Serialize)]
struct ProfilesPayload<'a> {
    profiles: &'a [ProfileRow<'a>],
}

fn load_settings(paths: &AppPaths) -> Result<AssistantSettings> {
    settings::load(paths.settings_dir()).map_err(CliError::from_display)
}

fn profiles(format: Format) -> Result<Outcome> {
    let paths = AppPaths::resolve()?;
    let settings = load_settings(&paths)?;
    let rows: Vec<ProfileRow<'_>> = settings
        .profiles
        .iter()
        .map(|profile| ProfileRow {
            id: &profile.id,
            name: &profile.display_name,
            kind: profile.kind,
            model: &profile.model,
            active: profile.id == settings.active_profile,
            cloud: profile.is_cloud(),
            key_required: profile.key_required,
            key_stored: homedeck_ai_api::keys::has_profile_key(&profile.id),
        })
        .collect();
    if format.is_json() {
        output::emit_json("assistant-profiles", ProfilesPayload { profiles: &rows })?;
        return Ok(Outcome::Success);
    }
    for row in &rows {
        let place = if row.cloud { "cloud" } else { "this computer" };
        let key = match (row.key_required, row.key_stored) {
            (false, _) => "no key needed",
            (true, true) => "key stored",
            (true, false) => "no key",
        };
        output::line(format!(
            "{} {}  {}  [{place}, {key}]  model: {}",
            if row.active { "*" } else { " " },
            row.id,
            row.name,
            if row.model.is_empty() {
                "(none chosen)"
            } else {
                row.model
            },
        ));
    }
    Ok(Outcome::Success)
}

pub(crate) fn provider_for(profile: &ProviderProfile) -> Result<Box<dyn ChatProvider>> {
    if profile.kind == ProviderKind::Demo {
        return Ok(Box::new(DemoProvider));
    }
    homedeck_ai_api::provider_for(profile).map_err(CliError::from_display)
}

#[derive(Serialize)]
struct AskPayload<'a> {
    #[serde(flatten)]
    answer: &'a Answer,
    profile: &'a str,
}

fn ask(args: &AssistantAskArgs, format: Format) -> Result<Outcome> {
    let paths = AppPaths::resolve()?;
    let settings = load_settings(&paths)?;
    let id = args.profile.as_deref().unwrap_or(&settings.active_profile);
    let profile = settings.profile(id).ok_or_else(|| {
        CliError::message(format!(
            "there is no profile {id:?}; see `homedeck assistant profiles`"
        ))
    })?;
    let key = if profile.key_required || homedeck_ai_api::keys::has_profile_key(&profile.id) {
        homedeck_ai_api::keys::load_profile_key(&profile.id).ok()
    } else {
        None
    };
    let provider = provider_for(profile)?;
    let location = locate(&args.archive)?;
    drop(updated_reader(&location)?);
    let toolbox = KnowledgeToolBox::new(&location.index);
    let store = ConversationStore::open(&conversations_path(paths.data_dir()))
        .map_err(CliError::from_display)?;
    let sent = SentLog::new(sent_log_dir(paths.data_dir()));
    let _ = sent.prune(
        settings.sent_log.retention_days,
        settings.sent_log.max_megabytes.saturating_mul(1_048_576),
        homedeck_core::time::unix_timestamp_now(),
    );
    let config = homedeck_core::config::load(&paths);
    let env = Environment {
        provider: provider.as_ref(),
        toolbox: &toolbox,
        store: &store,
        sent_log: &sent,
        settings: &settings,
        profile,
        enabled: config.ai_api_enabled,
        key: key.as_deref(),
    };
    let cancel = super::interrupt::cancelled_by_signals();
    let stream = !format.is_json();
    let given = answer(
        &env,
        &Question {
            conversation: args.conversation.as_deref(),
            text: &args.question,
            pinned_period: args.period.as_deref(),
            now_unix: homedeck_core::time::unix_timestamp_now(),
        },
        &cancel,
        &mut |event| match event {
            Event::Delta(text) if stream => {
                let mut stdout = std::io::stdout().lock();
                let _ = stdout.write_all(text.as_bytes());
                let _ = stdout.flush();
            }
            Event::ToolFinished(step) => {
                output::note(format!("  {} -> {}", step.summary, step.outcome))
            }
            Event::NoToolsMode => output::note("this model cannot call tools; searching first"),
            _ => {}
        },
    )
    .map_err(CliError::from_display)?;
    if format.is_json() {
        output::emit_json(
            "assistant-ask",
            AskPayload {
                answer: &given,
                profile: &profile.id,
            },
        )?;
        return Ok(Outcome::Success);
    }
    output::line("");
    for citation in &given.citations {
        let mark = if citation.verified {
            "ok"
        } else {
            "NOT CONFIRMED"
        };
        output::note(format!("  {} {mark}", citation.source.marker()));
    }
    if given.period_required {
        output::note("the assistant needs a period: ask again with --period 7d, for example");
    }
    if given.cancelled {
        output::note("stopped");
    }
    output::note(format!("conversation {}", given.conversation_id));
    Ok(Outcome::Success)
}
