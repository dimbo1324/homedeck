#[cfg(test)]
mod extra_tests;
mod job;
mod report;
#[cfg(test)]
mod report_tests;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use homedeck_core::CancellationToken;
use homedeck_core::time::UtcDateTime;

use crate::context::Context;
use crate::model::{
    JobResult, JobStatus, LogLevel, REPORT_SCHEMA_VERSION, TranscribeEvent, TranscribeOptions,
    TranscribeReport,
};
use crate::plan::{Prepared, prepare};
use crate::process::SystemLauncher;
use crate::{Result, TranscribeError};
use job::{JobEnv, cancelled_result, run_job};
use report::Reporter;

/// Transcribes the recordings of `options`, `options.parallel` at a time, reporting every
/// stage through `on_event`. A recording that fails does not stop the others; a cancelled
/// token kills the running engines and marks what is left as cancelled.
///
/// Refuses before any work starts when the options or the tools are wrong; see
/// [`crate::plan`], which refuses the same things.
pub fn run(
    options: &TranscribeOptions,
    model_preferences: &BTreeMap<String, String>,
    cancel: &CancellationToken,
    on_event: &(dyn Fn(TranscribeEvent) + Sync),
) -> Result<TranscribeReport> {
    let launcher = SystemLauncher;
    let context = Context::detect(&launcher, options.tools_dir.as_deref())?;
    run_with(&context, options, model_preferences, cancel, on_event)
}

pub(crate) fn run_with(
    context: &Context<'_>,
    options: &TranscribeOptions,
    model_preferences: &BTreeMap<String, String>,
    cancel: &CancellationToken,
    on_event: &(dyn Fn(TranscribeEvent) + Sync),
) -> Result<TranscribeReport> {
    let prepared = prepare(context, options, model_preferences, cancel)?;
    if prepared.jobs.is_empty() {
        return Err(TranscribeError::NoInputs);
    }
    create_destination(&prepared)?;
    context
        .layout
        .sweep_stale_work(crate::layout::STALE_WORK_AGE);
    let started_utc = UtcDateTime::now().format_iso8601_utc();

    let durations: Vec<Option<f64>> = prepared
        .jobs
        .iter()
        .map(|job| job.plan.duration_secs)
        .collect();
    let reporter = Reporter::new(on_event, &durations);
    reporter.emit(TranscribeEvent::Planned {
        plan: prepared.plan.clone(),
    });
    let _awake = match homedeck_system::KeepAwake::acquire("transcribing recordings") {
        Ok(guard) => Some(guard),
        Err(error) => {
            reporter.log(
                None,
                LogLevel::Warning,
                &format!("{}: {error}", crate::warning::KEEP_AWAKE_UNAVAILABLE),
            );
            None
        }
    };

    let env = JobEnv {
        context,
        options,
        prepared: &prepared,
        threads: prepared.plan.threads_per_job,
        cancel,
        reporter: &reporter,
    };
    let results = run_pool(&env, options.parallel as usize);
    reporter.finish();

    let cancelled = results
        .iter()
        .any(|result| result.status == JobStatus::Cancelled);
    Ok(TranscribeReport {
        schema_version: REPORT_SCHEMA_VERSION,
        started_utc,
        finished_utc: UtcDateTime::now().format_iso8601_utc(),
        batch_folder: prepared.plan.batch_folder.clone(),
        jobs: results,
        cancelled,
    })
}

fn create_destination(prepared: &Prepared) -> Result<()> {
    let folder = match &prepared.plan.batch_folder {
        Some(_) => prepared.jobs[0]
            .folder
            .parent()
            .unwrap_or(&prepared.destination),
        None => &prepared.destination,
    };
    std::fs::create_dir_all(folder).map_err(|source| TranscribeError::Destination {
        path: folder.to_path_buf(),
        reason: source.to_string(),
    })
}

fn run_pool(env: &JobEnv<'_, '_>, parallel: usize) -> Vec<JobResult> {
    let jobs = &env.prepared.jobs;
    let slots: Mutex<Vec<Option<JobResult>>> = Mutex::new(jobs.iter().map(|_| None).collect());
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..parallel.min(jobs.len()) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::SeqCst);
                    let Some(job) = jobs.get(index) else {
                        return;
                    };
                    let result = if env.cancel.is_cancelled() {
                        let result = cancelled_result(job);
                        env.reporter.job_finished(result.clone());
                        result
                    } else {
                        run_job(env, job)
                    };
                    if let Ok(mut slots) = slots.lock() {
                        slots[index] = Some(result);
                    }
                }
            });
        }
    });
    slots
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .into_iter()
        .zip(jobs)
        .map(|(slot, job)| slot.unwrap_or_else(|| cancelled_result(job)))
        .collect()
}
