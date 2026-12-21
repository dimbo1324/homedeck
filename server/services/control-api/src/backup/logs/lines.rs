//! Docker's log stream as lines: un-framing, timestamps, and the JSON-lines record each line
//! becomes.

use jiff::Timestamp;

/// Cuts Docker's stream into lines, whatever size the pieces it arrives in. Without a
/// terminal Docker sends frames (8-byte header: stream, three zeros, big-endian length);
/// with one it sends plain text, which is passed through.
#[derive(Debug, Default)]
pub(crate) struct LineSplitter {
    mode: Option<bool>,
    raw: Vec<u8>,
    line: Vec<u8>,
}

impl LineSplitter {
    pub(crate) fn feed(&mut self, bytes: &[u8], lines: &mut Vec<Vec<u8>>) {
        self.raw.extend_from_slice(bytes);
        if self.mode.is_none() {
            if self.raw.len() < 8 {
                return;
            }
            self.mode = Some(self.raw[0] <= 2 && self.raw[1..4] == [0, 0, 0]);
        }
        if self.mode == Some(true) {
            self.drain_frames(lines);
        } else {
            let text = std::mem::take(&mut self.raw);
            self.push_text(&text, lines);
        }
    }

    pub(crate) fn finish(&mut self, lines: &mut Vec<Vec<u8>>) {
        if self.mode.is_none() {
            let text = std::mem::take(&mut self.raw);
            self.push_text(&text, lines);
        }
        if !self.line.is_empty() {
            lines.push(std::mem::take(&mut self.line));
        }
    }

    fn drain_frames(&mut self, lines: &mut Vec<Vec<u8>>) {
        loop {
            if self.raw.len() < 8 {
                return;
            }
            let size = usize::try_from(u32::from_be_bytes([
                self.raw[4],
                self.raw[5],
                self.raw[6],
                self.raw[7],
            ]))
            .unwrap_or(usize::MAX);
            let end = size.saturating_add(8);
            if self.raw.len() < end {
                return;
            }
            let frame: Vec<u8> = self.raw.drain(..end).collect();
            self.push_text(&frame[8..], lines);
        }
    }

    fn push_text(&mut self, text: &[u8], lines: &mut Vec<Vec<u8>>) {
        for part in text.split_inclusive(|byte| *byte == b'\n') {
            self.line.extend_from_slice(part);
            if self.line.last() == Some(&b'\n') {
                self.line.pop();
                if self.line.last() == Some(&b'\r') {
                    self.line.pop();
                }
                lines.push(std::mem::take(&mut self.line));
            }
        }
    }
}

/// A line of a `timestamps=1` stream: the instant Docker stamped it with, and the text.
pub(crate) fn split_timestamp(line: &[u8]) -> Option<(Timestamp, &[u8])> {
    let space = line.iter().position(|byte| *byte == b' ')?;
    let stamp = std::str::from_utf8(&line[..space]).ok()?;
    let at = stamp.parse::<Timestamp>().ok()?;
    Some((at, &line[space + 1..]))
}

/// One JSON object per line. A line the service wrote as a JSON object is kept byte for
/// byte; anything else (a database's or a broker's text) is wrapped, so every line of the
/// file parses.
pub(crate) fn record(at: Timestamp, text: &[u8]) -> Vec<u8> {
    let is_object = text.first() == Some(&b'{')
        && serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(text).is_ok();
    let mut out = if is_object {
        text.to_vec()
    } else {
        let raw = String::from_utf8_lossy(text);
        serde_json::to_vec(&serde_json::json!({ "ts": at.to_string(), "raw": raw }))
            .unwrap_or_default()
    };
    out.push(b'\n');
    out
}

/// `<from>_<to>` of a file of lines, filesystem-safe, in UTC.
pub(crate) fn range_name(from: Timestamp, to: Timestamp) -> String {
    let format = |at: Timestamp| at.strftime("%Y-%m-%dT%H-%M-%SZ").to_string();
    format!("{}_{}", format(from), format(to))
}

#[cfg(test)]
mod tests;
