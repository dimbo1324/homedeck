//! The weekly report's observations: fixed codes with the number behind each, so the owner sees
//! what to improve, add or remove. Pure, over the finished body of the report.

use server_common::api::{Finding, WeeklyReport, observation as code};

const FAILING_PERCENT: f64 = 10.0;
const FAILING_MIN_COUNT: i64 = 3;
const SLOW_USER_FACING_MS: u64 = 30_000;
const FALLBACK_PERCENT: f64 = 20.0;
const FALLBACK_MIN_CALLS: i64 = 10;
const TOKENS_UP_PERCENT: f64 = 50.0;
const TOKENS_UP_MIN: i64 = 50_000;
const FULL_SOON_DAYS: u32 = 30;
const SIZE_GROWTH_PERCENT: f64 = 25.0;
const MESSAGES_DROP_PERCENT: f64 = -50.0;
const MESSAGES_DROP_MIN_PREVIOUS: i64 = 100;
const RATINGS_MIN_EACH_WEEK: i64 = 5;
const RATINGS_DROP_POINTS: f64 = 15.0;
const LIMIT_HIT_DAYS: u32 = 3;
const USER_FACING: [&str; 4] = ["tools.", "http.", "bot.", "agent."];

pub(crate) fn observe(report: &WeeklyReport) -> Vec<Finding> {
    let mut found = Vec::new();
    if !report.enough_history {
        found.push(Finding::new(
            code::TOO_LITTLE_HISTORY,
            None,
            Some(f64::from(report.history_days)),
        ));
    }
    for failure in &report.failures {
        if failure.percent >= FAILING_PERCENT && failure.count >= FAILING_MIN_COUNT {
            found.push(Finding::new(
                code::PROCESS_FAILING,
                Some(failure.process.as_str()),
                Some(failure.percent),
            ));
        }
    }
    for failure in &report.new_failures {
        found.push(Finding::new(
            code::FAILURE_NEW,
            Some(failure.process.as_str()),
            Some(failure.count as f64),
        ));
    }
    for speed in &report.slower {
        found.push(Finding::new(
            code::PROCESS_SLOWER,
            Some(speed.process.as_str()),
            speed.ratio,
        ));
    }
    for speed in &report.slowest {
        let user_facing = USER_FACING
            .iter()
            .any(|prefix| speed.process.starts_with(prefix));
        if user_facing && speed.p95_ms >= SLOW_USER_FACING_MS {
            found.push(Finding::new(
                code::PROCESS_SLOW,
                Some(speed.process.as_str()),
                Some(speed.p95_ms as f64 / 1000.0),
            ));
        }
    }
    for tool in &report.tools.idle {
        found.push(Finding::new(code::TOOL_UNUSED, Some(tool.as_str()), None));
    }
    for command in &report.commands.idle {
        found.push(Finding::new(
            code::COMMAND_UNUSED,
            Some(command.as_str()),
            None,
        ));
    }
    if report.enough_history {
        for preset in &report.presets.never {
            found.push(Finding::new(
                code::PRESET_UNUSED,
                Some(preset.as_str()),
                None,
            ));
        }
    }
    models(report, &mut found);
    ratings(report, &mut found);
    spending(report, &mut found);
    storage(report, &mut found);
    found
}

fn models(report: &WeeklyReport, found: &mut Vec<Finding>) {
    for model in &report.models {
        let answered = model.calls - model.failed;
        if answered >= FALLBACK_MIN_CALLS {
            let percent = model.fallbacks as f64 * 100.0 / answered as f64;
            if percent >= FALLBACK_PERCENT {
                found.push(Finding::new(
                    code::FALLBACKS_HIGH,
                    Some(model.alias.as_str()),
                    Some(percent),
                ));
            }
        }
        let tokens = model.tokens_in + model.tokens_out;
        if let (true, Some(previous)) = (report.enough_history, model.previous_tokens)
            && previous > 0
            && tokens >= TOKENS_UP_MIN
        {
            let percent = (tokens - previous) as f64 * 100.0 / previous as f64;
            if percent >= TOKENS_UP_PERCENT {
                found.push(Finding::new(
                    code::TOKENS_UP,
                    Some(model.alias.as_str()),
                    Some(percent),
                ));
            }
        }
    }
}

fn ratings(report: &WeeklyReport, found: &mut Vec<Finding>) {
    let ratings = &report.ratings;
    let (Some(now), Some(before)) = (ratings.good_percent, ratings.previous_good_percent) else {
        return;
    };
    let enough = ratings.up + ratings.down >= RATINGS_MIN_EACH_WEEK
        && ratings.previous_up + ratings.previous_down >= RATINGS_MIN_EACH_WEEK;
    if enough && before - now >= RATINGS_DROP_POINTS {
        found.push(Finding::new(
            code::ANSWERS_RATED_WORSE,
            None,
            Some(before - now),
        ));
    }
}

fn spending(report: &WeeklyReport, found: &mut Vec<Finding>) {
    for line in &report.spending {
        if line.days_at_limit >= LIMIT_HIT_DAYS {
            found.push(Finding::new(
                code::LIMIT_HIT_OFTEN,
                Some(line.alias.as_str()),
                Some(f64::from(line.days_at_limit)),
            ));
        }
    }
}

fn storage(report: &WeeklyReport, found: &mut Vec<Finding>) {
    for forecast in &report.disk_forecasts {
        if let Some(days) = forecast.days_left
            && days <= FULL_SOON_DAYS
        {
            found.push(Finding::new(
                code::DISK_FULL_SOON,
                Some(forecast.volume.as_str()),
                Some(f64::from(days)),
            ));
        }
    }
    if !report.enough_history {
        return;
    }
    for line in &report.growth {
        let Some(percent) = line.change_percent else {
            continue;
        };
        match line.subject.as_str() {
            "database" if percent >= SIZE_GROWTH_PERCENT => {
                found.push(Finding::new(code::DATABASE_GROWING, None, Some(percent)));
            }
            "backups" if percent >= SIZE_GROWTH_PERCENT => {
                found.push(Finding::new(code::BACKUPS_GROWING, None, Some(percent)));
            }
            "messages_per_week"
                if percent <= MESSAGES_DROP_PERCENT
                    && line
                        .previous
                        .is_some_and(|previous| previous >= MESSAGES_DROP_MIN_PREVIOUS) =>
            {
                found.push(Finding::new(code::MESSAGES_DROPPED, None, Some(percent)));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
