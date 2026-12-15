//! Server-Sent Events, parsed from whatever pieces the network delivers.

use std::io::BufRead;

use homedeck_core::CancellationToken;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Debug, Default)]
pub struct SseParser {
    pending: Vec<u8>,
    event: Option<String>,
    data: Vec<String>,
}

impl SseParser {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.pending.extend_from_slice(chunk);
        let mut events = Vec::new();
        while let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            self.line(&line[..line.len() - 1], &mut events);
        }
        events
    }

    /// The stream ended: a last line without its newline, and an event without its blank line,
    /// still count.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut events = Vec::new();
        if !self.pending.is_empty() {
            let line = std::mem::take(&mut self.pending);
            self.line(&line, &mut events);
        }
        self.dispatch(&mut events);
        events
    }

    fn line(&mut self, raw: &[u8], events: &mut Vec<SseEvent>) {
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        let line = String::from_utf8_lossy(raw);
        if line.is_empty() {
            self.dispatch(events);
            return;
        }
        if line.starts_with(':') {
            return;
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line.as_ref(), ""),
        };
        match field {
            "event" => self.event = Some(value.to_string()),
            "data" => self.data.push(value.to_string()),
            _ => {}
        }
    }

    fn dispatch(&mut self, events: &mut Vec<SseEvent>) {
        if self.data.is_empty() {
            self.event = None;
            return;
        }
        events.push(SseEvent {
            event: self.event.take(),
            data: std::mem::take(&mut self.data).join("\n"),
        });
    }
}

/// How reading a stream ended.
#[derive(Debug, PartialEq, Eq)]
pub enum StreamEnd {
    Finished,
    Cancelled,
}

#[derive(Debug)]
pub enum StreamError {
    Read,
    Handler(String),
}

/// Reads `reader` line by line, handing each event to `on_event` (which answers `Ok(false)` to
/// stop early). The token is looked at between lines; on cancellation the reader is dropped by
/// the caller, which closes the connection.
pub fn read_events<R: BufRead>(
    mut reader: R,
    cancel: &CancellationToken,
    mut on_event: impl FnMut(SseEvent) -> Result<bool, String>,
) -> Result<StreamEnd, StreamError> {
    let mut parser = SseParser::default();
    let mut line = Vec::new();
    loop {
        if cancel.is_cancelled() {
            return Ok(StreamEnd::Cancelled);
        }
        line.clear();
        let read = reader
            .read_until(b'\n', &mut line)
            .map_err(|_| StreamError::Read)?;
        let events = if read == 0 {
            parser.finish()
        } else {
            parser.push(&line)
        };
        for event in events {
            if !on_event(event).map_err(StreamError::Handler)? {
                return Ok(StreamEnd::Finished);
            }
        }
        if read == 0 {
            return Ok(StreamEnd::Finished);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STREAM: &str = ": ping\nevent: message_start\ndata: {\"a\":1}\n\n\
        data: first\ndata: second\n\ndata: тест\r\n\r\nevent: x\ndata: [DONE]";

    fn whole() -> Vec<SseEvent> {
        let mut parser = SseParser::default();
        let mut events = parser.push(STREAM.as_bytes());
        events.extend(parser.finish());
        events
    }

    #[test]
    fn the_sse_parser_handles_comments_multiline_data_and_a_missing_final_newline() {
        let events = whole();
        assert_eq!(events.len(), 4);
        assert_eq!(events[0].event.as_deref(), Some("message_start"));
        assert_eq!(events[0].data, "{\"a\":1}");
        assert_eq!(events[1].data, "first\nsecond");
        assert_eq!(events[2].data, "тест");
        assert_eq!(events[3].event.as_deref(), Some("x"));
        assert_eq!(events[3].data, "[DONE]");
    }

    #[test]
    fn the_sse_parser_gives_the_same_events_for_every_split_point() {
        let bytes = STREAM.as_bytes();
        let expected = whole();
        for cut in 0..=bytes.len() {
            let mut parser = SseParser::default();
            let mut events = parser.push(&bytes[..cut]);
            events.extend(parser.push(&bytes[cut..]));
            events.extend(parser.finish());
            assert_eq!(events, expected, "split at {cut}");
        }
    }

    #[test]
    fn an_event_without_data_is_not_delivered() {
        let mut parser = SseParser::default();
        let mut events = parser.push(b"event: ping\n\n");
        events.extend(parser.finish());
        assert!(events.is_empty());
    }

    #[test]
    fn reading_stops_between_lines_once_cancelled() {
        let cancel = CancellationToken::new();
        let mut seen = 0;
        let end = read_events(
            std::io::Cursor::new(b"data: 1\n\ndata: 2\n\ndata: 3\n\n".to_vec()),
            &cancel,
            |_| {
                seen += 1;
                cancel.cancel();
                Ok(true)
            },
        )
        .unwrap();
        assert_eq!(end, StreamEnd::Cancelled);
        assert_eq!(seen, 1);
    }
}
