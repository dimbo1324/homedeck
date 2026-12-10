use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::report::{Reporter, unix_millis};
use crate::MAX_LOG_MESSAGE_CHARS;
use crate::model::{JobResult, JobStatus, LogLevel, Overall, ProcessKind, Stage, TranscribeEvent};
use crate::overall::OVERALL_INTERVAL;

fn result(job: usize, status: JobStatus) -> JobResult {
    JobResult {
        job,
        status,
        outputs: Vec::new(),
        error_code: None,
        error: None,
        warnings: Vec::new(),
        device_used: None,
        elapsed_secs: 0.0,
        duration_secs: None,
        speakers: None,
        segments: 0,
    }
}

fn collect(durations: &[Option<f64>], act: impl FnOnce(&Reporter<'_>)) -> Vec<TranscribeEvent> {
    let events = Mutex::new(Vec::new());
    let sink = |event: TranscribeEvent| events.lock().unwrap().push(event);
    let reporter = Reporter::new(&sink, durations);
    act(&reporter);
    drop(reporter);
    events.into_inner().unwrap()
}

fn overalls(events: &[TranscribeEvent]) -> Vec<Overall> {
    events
        .iter()
        .filter_map(|event| match event {
            TranscribeEvent::Overall { overall } => Some(*overall),
            _ => None,
        })
        .collect()
}

#[test]
fn the_first_progress_is_followed_by_an_overall_and_an_immediate_second_is_not() {
    let events = collect(&[Some(100.0)], |reporter| {
        reporter.job_started(0);
        reporter.progress(0, 10.0, Some(10.0));
        reporter.progress(0, 20.0, Some(20.0));
    });
    assert!(matches!(events[0], TranscribeEvent::Progress { .. }));
    assert!(matches!(events[1], TranscribeEvent::Overall { .. }));
    assert!(matches!(events[2], TranscribeEvent::Progress { .. }));
    assert_eq!(events.len(), 3);
    assert_eq!(overalls(&events)[0].done_percent, 10.0);
    assert_eq!(overalls(&events)[0].jobs_running, 1);
}

#[test]
fn an_overall_is_due_again_after_the_interval() {
    let events = collect(&[Some(100.0)], |reporter| {
        reporter.job_started(0);
        reporter.progress(0, 10.0, None);
        std::thread::sleep(OVERALL_INTERVAL + Duration::from_millis(60));
        reporter.progress(0, 30.0, None);
    });
    let seen = overalls(&events);
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].done_percent, 30.0);
}

#[test]
fn progress_events_carry_their_job_percent_and_covered_audio() {
    let events = collect(&[Some(60.0), Some(60.0)], |reporter| {
        reporter.progress(1, 42.5, Some(25.5));
    });
    let TranscribeEvent::Progress {
        job,
        percent,
        processed_secs,
    } = events[0].clone()
    else {
        panic!("not progress");
    };
    assert_eq!((job, percent, processed_secs), (1, 42.5, Some(25.5)));
    assert_eq!(overalls(&events)[0].done_percent, 21.25);
}

#[test]
fn a_finished_job_is_reported_and_followed_by_the_overall_it_changed() {
    let events = collect(&[Some(10.0), Some(10.0)], |reporter| {
        reporter.job_started(0);
        reporter.job_finished(result(0, JobStatus::Done));
        reporter.job_started(1);
        reporter.job_finished(result(1, JobStatus::Failed));
    });
    assert_eq!(events.len(), 4);
    assert!(matches!(
        &events[0],
        TranscribeEvent::JobFinished { result } if result.job == 0
    ));
    let seen = overalls(&events);
    assert_eq!(seen[0].jobs_done, 1);
    assert_eq!(seen[0].done_percent, 50.0);
    assert_eq!(seen[0].jobs_running, 0);
    assert_eq!((seen[1].jobs_done, seen[1].jobs_failed), (1, 1));
    assert_eq!(seen[1].done_percent, 100.0);
    assert_eq!(seen[1].jobs_total, 2);
}

#[test]
fn a_cancelled_job_counts_as_neither_done_nor_failed_but_as_progress() {
    let events = collect(&[Some(10.0), Some(10.0)], |reporter| {
        reporter.job_finished(result(0, JobStatus::Cancelled));
    });
    let seen = overalls(&events)[0];
    assert_eq!(
        (seen.jobs_done, seen.jobs_failed, seen.jobs_running),
        (0, 0, 0)
    );
    assert_eq!(seen.done_percent, 50.0);
}

#[test]
fn finishing_always_reports_a_last_overall() {
    let events = collect(&[Some(10.0)], |reporter| {
        reporter.job_started(0);
        reporter.progress(0, 5.0, None);
        reporter.finish();
    });
    assert!(matches!(
        events.last(),
        Some(TranscribeEvent::Overall { .. })
    ));
    assert_eq!(overalls(&events).len(), 2);
}

#[test]
fn a_stage_event_names_the_job_stage_pid_and_process() {
    let events = collect(&[None], |reporter| {
        reporter.stage(0, Stage::PrintingPdf, Some(77), Some(ProcessKind::Browser));
        reporter.stage(0, Stage::WritingDocuments, None, None);
    });
    assert_eq!(
        events,
        [
            TranscribeEvent::Stage {
                job: 0,
                stage: Stage::PrintingPdf,
                pid: Some(77),
                process: Some(ProcessKind::Browser),
            },
            TranscribeEvent::Stage {
                job: 0,
                stage: Stage::WritingDocuments,
                pid: None,
                process: None,
            },
        ]
    );
}

#[test]
fn a_log_line_is_cut_to_the_console_limit_and_stamped() {
    let before = unix_millis();
    let events = collect(&[None], |reporter| {
        reporter.log(
            Some(0),
            LogLevel::Warning,
            &"ы".repeat(MAX_LOG_MESSAGE_CHARS * 3),
        );
        reporter.log(None, LogLevel::Info, "short");
    });
    let TranscribeEvent::Log {
        job,
        level,
        at_unix_ms,
        message,
    } = events[0].clone()
    else {
        panic!("not a log");
    };
    assert_eq!((job, level), (Some(0), LogLevel::Warning));
    assert_eq!(message.chars().count(), MAX_LOG_MESSAGE_CHARS);
    assert!(at_unix_ms >= before);
    assert!(
        matches!(&events[1], TranscribeEvent::Log { job: None, message, .. } if message == "short")
    );
}

#[test]
fn events_from_many_threads_are_delivered_one_at_a_time() {
    let inside = AtomicUsize::new(0);
    let delivered = AtomicUsize::new(0);
    let overlapped = AtomicUsize::new(0);
    let sink = |_: TranscribeEvent| {
        if inside.fetch_add(1, Ordering::SeqCst) != 0 {
            overlapped.fetch_add(1, Ordering::SeqCst);
        }
        std::thread::yield_now();
        delivered.fetch_add(1, Ordering::SeqCst);
        inside.fetch_sub(1, Ordering::SeqCst);
    };
    let durations = vec![Some(10.0); 8];
    let reporter = Reporter::new(&sink, &durations);
    std::thread::scope(|scope| {
        for job in 0..8 {
            let reporter = &reporter;
            scope.spawn(move || {
                reporter.job_started(job);
                for step in 0..25 {
                    reporter.log(Some(job), LogLevel::Info, "line");
                    reporter.progress(job, f32::from(step as u8), None);
                }
                reporter.job_finished(result(job, JobStatus::Done));
            });
        }
    });
    assert_eq!(overlapped.load(Ordering::SeqCst), 0);
    assert!(delivered.load(Ordering::SeqCst) >= 8 * 25 * 2 + 8 * 2);
}

#[test]
fn overall_percent_never_goes_down_across_a_whole_run() {
    let events = collect(&[Some(30.0), Some(60.0), None], |reporter| {
        for job in 0..3 {
            reporter.job_started(job);
            for percent in [10.0, 5.0, 60.0, 30.0, 100.0] {
                reporter.progress(job, percent, None);
                reporter.finish();
            }
            reporter.job_finished(result(job, JobStatus::Done));
        }
    });
    let seen = overalls(&events);
    assert!(
        seen.windows(2)
            .all(|pair| pair[0].done_percent <= pair[1].done_percent)
    );
    assert_eq!(seen.last().unwrap().done_percent, 100.0);
    assert_eq!(seen.last().unwrap().jobs_done, 3);
}

#[test]
fn the_unix_clock_is_after_the_year_2020() {
    assert!(unix_millis() > 1_577_836_800_000);
}
