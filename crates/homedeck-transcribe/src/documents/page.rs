use super::labels::Labels;
use super::transcript::{RunInfo, Segment, Transcript, clock};

pub(crate) const PALETTE: [&str; 16] = [
    "#2563eb", "#dc2626", "#059669", "#d97706", "#7c3aed", "#db2777", "#0891b2", "#65a30d",
    "#ea580c", "#4f46e5", "#be123c", "#0d9488", "#a16207", "#9333ea", "#0284c7", "#57534e",
];

const STYLE: &str = r#"
@page {
  size: A4;
  margin: 16mm 15mm 18mm;
  @bottom-left { content: "{footer}"; font: 8pt "Segoe UI", sans-serif; color: #9ca3af; }
  @bottom-right {
    content: counter(page) " / " counter(pages);
    font: 8pt "Segoe UI", sans-serif;
    color: #9ca3af;
  }
}
* { box-sizing: border-box; }
body { margin: 0; font: 10.5pt/1.55 "Segoe UI", "Helvetica Neue", Arial, sans-serif; color: #1f2937; }
header { border-bottom: 2px solid #111827; padding-bottom: 6mm; margin-bottom: 6mm; }
.kind { font-size: 8.5pt; letter-spacing: .18em; text-transform: uppercase; color: #6b7280; }
h1 { font-size: 24pt; line-height: 1.15; margin: 1.5mm 0 4mm; color: #111827; }
.meta { display: grid; grid-template-columns: repeat(4, auto); gap: 1mm 8mm; justify-content: start; }
.meta dt { font-size: 7.5pt; text-transform: uppercase; letter-spacing: .08em; color: #9ca3af; }
.meta dd { margin: 0; font-size: 9.5pt; color: #374151; }
.note { margin-top: 4mm; font-size: 8.5pt; color: #6b7280; }
.legend { margin-top: 5mm; }
.legend h2 { font-size: 8.5pt; text-transform: uppercase; letter-spacing: .1em; color: #6b7280; margin: 0 0 2mm; }
.legend ul { list-style: none; margin: 0; padding: 0; columns: 2; column-gap: 10mm; }
.legend li { break-inside: avoid; display: grid; grid-template-columns: 20mm 1fr 24mm;
  align-items: center; gap: 3mm; font-size: 9pt; padding: .8mm 0; }
.legend .name { font-weight: 600; }
.bar { display: block; position: relative; height: 2.2mm; background: #f3f4f6; border-radius: 1mm; }
.bar span { display: block; position: absolute; inset: 0 auto 0 0; border-radius: 1mm; }
.share { font-size: 8pt; color: #6b7280; }
.turn { display: grid; grid-template-columns: 27mm 1fr; column-gap: 4mm; margin-top: 3.2mm; }
.turn .who { text-align: right; padding-top: .4mm; }
.turn .name { display: block; font-weight: 600; font-size: 8.8pt; line-height: 1.25; }
.time { font: 8pt Consolas, "Cascadia Mono", monospace; color: #9ca3af; }
.turn .text { border-left: 2.5px solid #d1d5db; padding-left: 4mm; }
.turn .text p { margin: 0 0 1.6mm; orphans: 2; widows: 2; }
.turn .text p .time { margin-right: 2mm; }
"#;

/// The transcript as one printable HTML page (A4): header, speaker legend, one colour per
/// speaker. Every piece of text is escaped and nothing is fetched.
pub(crate) fn html(transcript: &Transcript, info: &RunInfo, labels: Labels) -> String {
    let footer = css_string(&labels.title(&info.file_name));
    let style = STYLE.replace("{footer}", &footer);
    [
        "<!doctype html>".to_string(),
        format!(
            "<html lang=\"{}\"><head><meta charset=\"utf-8\">",
            escape(&info.language)
        ),
        format!(
            "<title>{}</title><style>{style}</style></head><body>",
            escape(&title(&info.file_name))
        ),
        header(transcript, info, labels),
        body(transcript, labels),
        "</body></html>".to_string(),
    ]
    .join("\n")
}

pub(crate) fn colour(speaker: Option<u32>) -> &'static str {
    match speaker {
        None => "#9ca3af",
        Some(speaker) => PALETTE[speaker as usize % PALETTE.len()],
    }
}

fn title(file_name: &str) -> String {
    let stem = file_name
        .rsplit_once('.')
        .map_or(file_name, |(stem, _)| stem);
    stem.replace('_', " ")
}

pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#x27;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// For a CSS string inside a `<style>` element: the quote, the backslash and anything that
/// could end the string or the element are written as escapes.
fn css_string(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '<' => escaped.push_str("\\3c "),
            '>' => escaped.push_str("\\3e "),
            '&' => escaped.push_str("\\26 "),
            control if control.is_control() => escaped.push(' '),
            other => escaped.push(other),
        }
    }
    escaped
}

fn header(transcript: &Transcript, info: &RunInfo, labels: Labels) -> String {
    let elapsed = info.elapsed_s.map(clock);
    let made = labels.made_value(&info.finished_utc, elapsed.as_deref());
    let fields = [
        (labels.duration(), clock(info.duration_s)),
        (labels.language(), info.language.clone()),
        (labels.model(), info.model_title.clone()),
        (labels.made(), made),
    ];
    let meta: String = fields
        .iter()
        .map(|(label, value)| {
            format!(
                "<div><dt>{}</dt><dd>{}</dd></div>",
                escape(label),
                escape(value)
            )
        })
        .collect();
    format!(
        "<header><div class=\"kind\">{}</div><h1>{}</h1><dl class=\"meta\">{meta}</dl>{}<div class=\"note\">{}</div></header>",
        escape(labels.pdf_kind()),
        escape(&title(&info.file_name)),
        legend(transcript, labels),
        escape(labels.note()),
    )
}

fn legend(transcript: &Transcript, labels: Labels) -> String {
    let times = transcript.speaking_time();
    if times.is_empty() {
        return String::new();
    }
    let total = Some(times.values().sum::<f64>())
        .filter(|total| *total > 0.0)
        .unwrap_or(1.0);
    let longest = Some(times.values().copied().fold(0.0, f64::max))
        .filter(|longest| *longest > 0.0)
        .unwrap_or(1.0);

    let mut ordered: Vec<(u32, f64)> = times.into_iter().collect();
    ordered.sort_by(|left, right| right.1.total_cmp(&left.1));
    let rows: String = ordered
        .into_iter()
        .map(|(speaker, seconds)| {
            let colour = colour(Some(speaker));
            let percent = (100.0 * seconds / total).round_ties_even() as i64;
            let share = labels.pdf_share(&clock(seconds), percent);
            format!(
                "<li><span class=\"name\" style=\"color:{colour}\">{}</span><span class=\"bar\"><span style=\"width:{:.1}%;background:{colour}\"></span></span><span class=\"share\">{}</span></li>",
                escape(&labels.speaker(speaker + 1)),
                100.0 * seconds / longest,
                escape(&share),
            )
        })
        .collect();
    format!(
        "<section class=\"legend\"><h2>{}</h2><ul>{rows}</ul></section>",
        escape(labels.pdf_speakers())
    )
}

fn body(transcript: &Transcript, labels: Labels) -> String {
    let mut turns: Vec<(Option<u32>, Vec<&Segment>)> = Vec::new();
    for segment in &transcript.segments {
        match turns.last_mut() {
            Some((speaker, segments)) if *speaker == segment.speaker => {
                segments.push(segment);
            }
            _ => turns.push((segment.speaker, vec![segment])),
        }
    }
    let blocks: String = turns
        .iter()
        .map(|(speaker, segments)| turn(*speaker, segments, labels))
        .collect();
    format!("<main>{blocks}</main>")
}

fn turn(speaker: Option<u32>, segments: &[&Segment], labels: Labels) -> String {
    let colour = colour(speaker);
    let name = speaker.map_or_else(String::new, |speaker| escape(&labels.speaker(speaker + 1)));
    let first = segments[0];
    let paragraphs: String = std::iter::once(format!("<p>{}</p>", escape(&first.text)))
        .chain(segments[1..].iter().map(|segment| {
            format!(
                "<p><span class=\"time\">{}</span>{}</p>",
                clock(segment.start_ms as f64 / 1000.0),
                escape(&segment.text)
            )
        }))
        .collect();
    format!(
        "<section class=\"turn\"><div class=\"who\"><span class=\"name\" style=\"color:{colour}\">{name}</span><span class=\"time\">{}</span></div><div class=\"text\" style=\"border-color:{colour}\">{paragraphs}</div></section>",
        clock(first.start_ms as f64 / 1000.0),
    )
}
