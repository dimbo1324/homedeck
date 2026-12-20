use super::{LOG_SERVICES, RESTART_SERVICES, container_name, demultiplex};

fn frame(stream: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![stream, 0, 0, 0];
    out.extend_from_slice(&u32::try_from(payload.len()).expect("small").to_be_bytes());
    out.extend_from_slice(payload);
    out
}

#[test]
fn stdout_and_stderr_frames_are_joined_without_their_headers() {
    let mut raw = frame(1, b"first line\n");
    raw.extend(frame(2, b"second line\n"));
    raw.extend(frame(1, b"third\n"));
    assert_eq!(demultiplex(&raw), "first line\nsecond line\nthird\n");
}

#[test]
fn a_container_with_a_terminal_sends_plain_text_that_passes_through() {
    assert_eq!(
        demultiplex(b"plain log line\nanother\n"),
        "plain log line\nanother\n"
    );
}

#[test]
fn text_that_starts_with_a_low_byte_but_is_not_a_frame_is_plain() {
    assert_eq!(demultiplex(b"\x01abc"), "\u{1}abc");
}

#[test]
fn a_frame_cut_short_yields_what_arrived() {
    let mut raw = frame(1, b"complete\n");
    let mut cut = frame(1, b"truncated payload");
    cut.truncate(8 + 4);
    raw.extend(cut);
    assert_eq!(demultiplex(&raw), "complete\ntrun");
}

#[test]
fn a_length_larger_than_the_data_does_not_overrun() {
    let mut raw = vec![1, 0, 0, 0];
    raw.extend_from_slice(&u32::MAX.to_be_bytes());
    raw.extend_from_slice(b"short");
    assert_eq!(demultiplex(&raw), "short");
}

#[test]
fn nothing_demultiplexes_to_nothing() {
    assert_eq!(demultiplex(b""), "");
}

#[test]
fn invalid_utf8_is_replaced_not_fatal() {
    let raw = frame(1, &[0x66, 0xFF, 0x6F]);
    assert_eq!(demultiplex(&raw), "f\u{FFFD}o");
}

#[test]
fn container_names_follow_the_compose_project() {
    assert_eq!(
        container_name("homedeck-server", "bot"),
        "homedeck-server-bot-1"
    );
    assert_eq!(
        container_name("other", "control-api"),
        "other-control-api-1"
    );
}

#[test]
fn restarts_exclude_the_data_stores_the_bus_and_this_api() {
    for service in ["postgres", "nats", "valkey", "control-api"] {
        assert!(!RESTART_SERVICES.contains(&service), "{service}");
    }
    for service in ["collector", "bot", "linker"] {
        assert!(RESTART_SERVICES.contains(&service), "{service}");
    }
}

#[test]
fn everything_that_may_be_restarted_may_also_be_read() {
    for service in RESTART_SERVICES {
        assert!(LOG_SERVICES.contains(&service), "{service}");
    }
}

#[test]
fn service_names_are_plain_so_they_cannot_alter_the_proxy_path() {
    for service in LOG_SERVICES.iter().chain(RESTART_SERVICES.iter()) {
        assert!(
            service.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
            "{service}"
        );
    }
}
