use jiff::tz::TimeZone;
use reqwest::Method;
use server_common::api::{MorningReport, WeeklyReport};
use server_common::report_render::{self, Style};

use super::Context;
use crate::args::ReportChoice;
use crate::client::{LONG, Target, decode};
use crate::error::CliError;

pub(crate) async fn run(
    context: &Context,
    kind: ReportChoice,
    fresh: bool,
) -> Result<(), CliError> {
    let (name, query) = match kind {
        ReportChoice::Morning => ("morning", fresh_query(fresh)),
        ReportChoice::Weekly => ("weekly", fresh_query(fresh)),
    };
    let value = context
        .client
        .call(
            Target::Api,
            Method::GET,
            &["v1", "reports", name],
            &query,
            None,
            LONG * 3,
        )
        .await?;
    match kind {
        ReportChoice::Morning => {
            context.show(value, |report: MorningReport| render_morning(&report))
        }
        ReportChoice::Weekly => {
            let report: WeeklyReport = decode(value.clone())?;
            context.show(value, |_: WeeklyReport| render_weekly(&report))
        }
    }
}

fn fresh_query(fresh: bool) -> Vec<(&'static str, String)> {
    if fresh {
        vec![("fresh", "true".to_string())]
    } else {
        Vec::new()
    }
}

fn render_morning(report: &MorningReport) -> String {
    report_render::morning(report, &TimeZone::system(), Style::Plain)
}

fn render_weekly(report: &WeeklyReport) -> String {
    report_render::weekly(report, &TimeZone::system(), Style::Plain)
}

#[cfg(test)]
mod tests;
