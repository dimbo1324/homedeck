"""The `records` set: record lines, byte for byte (guide section 6.2 and 6.3)."""

from __future__ import annotations

import json
from typing import Any

import gen_support as support

MEDIA_FULL = {
    "type": "video",
    "mime": "video/mp4",
    "size": 1048576,
    "duration": 61,
    "width": 1280,
    "height": 720,
    "file_name": "clip.mp4",
    "file": "media/2026-11/4821.mp4",
}
MEDIA_ONLY_TYPE = {
    "type": "photo",
    "mime": None,
    "size": None,
    "duration": None,
    "width": None,
    "height": None,
    "file_name": None,
    "file": None,
}
MEDIA_TYPES = ("photo", "sticker", "voice", "video_note", "video", "audio", "document")
SERVICES = (
    "join", "leave", "pin", "title_change", "photo_change", "delete_photo", "created",
    "migrate", "topic_create", "topic_edit", "call", "other",
)  # fmt: skip


def message_dict(**over: Any) -> dict[str, Any]:
    base: dict[str, Any] = {
        "v": 1,
        "kind": "message",
        "source": "telegram",
        "chat_id": support.CHAT_ID,
        "msg_id": 4821,
        "date": "2026-11-30T15:04:05Z",
        "edit_date": None,
        "fetched_at": "2026-11-30T15:04:09Z",
        "sender_id": None,
        "sender_name": None,
        "sender_username": None,
        "text": "",
        "reply_to_msg_id": None,
        "topic_id": None,
        "grouped_id": None,
        "forwarded": False,
        "service": None,
        "link": None,
        "media": None,
    }
    base.update(over)
    return base


def control_characters() -> str:
    return "".join(chr(code) for code in range(32))


def big_text() -> str:
    chunk = (
        'Line one with "quotes", a backslash \\ and a tab\t.\n'
        "Plain words repeat here to fill the space: alpha beta gamma delta epsilon zeta eta theta.\n"
        f"{support.RU_HELLO} / {support.ES_TEXT} / {support.EMOJI_TEXT}\n"
    )
    text = ""
    while len(text.encode("utf-8")) < 100 * 1024:
        text += chunk
    return text


def encode_cases() -> list[tuple[str, str, dict[str, Any], dict[str, Any]]]:
    """(id, description, record dict in on-disk form, parameters)."""
    cases: list[tuple[str, str, dict[str, Any], dict[str, Any]]] = []

    def add(case_id: str, description: str, record: dict[str, Any], **params: Any) -> None:
        cases.append((case_id, description, record, params))

    add("message_all_fields", "every field filled", message_dict(
        edit_date="2026-11-30T15:10:00Z", sender_id=555000111, sender_name="Test User",
        sender_username="test_user", text="Does any bank open an account?", reply_to_msg_id=4810,
        topic_id=7, grouped_id=13979000000001, forwarded=True, service="pin",
        link="https://t.me/c/1234567890/4821", media=MEDIA_FULL,
    ))  # fmt: skip
    add("message_all_null", "every optional field null, empty text", message_dict())
    for field, value in (
        ("edit_date", "2026-12-01T00:00:00Z"), ("sender_id", 42), ("sender_name", "Name"),
        ("sender_username", "name_bot"), ("reply_to_msg_id", 1), ("topic_id", 2),
        ("grouped_id", 3), ("forwarded", True), ("service", "join"),
        ("link", "https://t.me/example_group/4821"), ("media", MEDIA_FULL),
    ):  # fmt: skip
        add(f"message_only_{field}", f"only {field} filled", message_dict(**{field: value}))
    for service in SERVICES:
        add(f"message_service_{service}", "service kind", message_dict(service=service))
    add("message_media_minimal", "media with only a type", message_dict(media=MEDIA_ONLY_TYPE))
    for kind in MEDIA_TYPES:
        add(f"message_media_{kind}", "media type", message_dict(
            media={**MEDIA_ONLY_TYPE, "type": kind, "mime": "application/x-test", "size": 10},
        ))  # fmt: skip
    add("message_large_integers", "ids beyond 32 bits and beyond 2^53", message_dict(
        chat_id=-1009223372036854775, msg_id=9007199254740993, sender_id=9007199254740995,
        reply_to_msg_id=2147483649, grouped_id=9223372036854775807,
    ))  # fmt: skip
    add("text_empty", "empty text", message_dict(text=""))
    add("text_all_32_control_characters", "U+0000 to U+001F in one text",
        message_dict(text=control_characters()))  # fmt: skip
    add("text_control_characters_in_other_strings", "controls in sender_name, link, media",
        message_dict(sender_name="a\x01b\x1fc", link="x\ty\nz", media={
            **MEDIA_ONLY_TYPE, "file_name": "bad\r\nname\x7f.txt"}))  # fmt: skip
    add("text_slash_del_and_escapes", "slash and DEL stay raw; quote and backslash escape",
        message_dict(text='a/b\x7fc"d\\e</script>'))  # fmt: skip
    add("text_line_separators", "U+2028, U+2029, U+0085 escaped in text and other strings",
        message_dict(text="a\u2028b\u2029c\x85d", sender_name="n\u2028", link="l\u2029",
                     media={**MEDIA_ONLY_TYPE, "file_name": "f\x85.txt"}))  # fmt: skip
    add("text_other_unicode_stays_raw", "NEL neighbours: U+0084, U+0086, U+200B, U+FEFF, U+00A0",
        message_dict(text="\x84\x86\u200b\ufeff\u00a0\u2027\u202a"))  # fmt: skip
    add("text_emoji_outside_bmp", "astral characters, ZWJ, flags", message_dict(text=support.EMOJI_TEXT))
    add("text_cyrillic", "Cyrillic text and names", message_dict(
        text=support.RU_HELLO, sender_name=support.RU_HELLO[:6], sender_username="ru_user"))  # fmt: skip
    add("text_spanish", "Spanish letters", message_dict(text=support.ES_TEXT))
    add("text_right_to_left", "Hebrew, Arabic and bidi controls", message_dict(text=support.RTL_TEXT))
    add("text_decomposed_is_not_normalized", "NFD text stays NFD", message_dict(
        text="e\u0301 n\u0303 \u0438\u0306"))  # fmt: skip
    add("text_100_kb", "a text of about 100 KiB", message_dict(text=big_text()))
    add("edit_basic", "edit record", {
        "v": 1, "kind": "edit", "chat_id": support.CHAT_ID, "msg_id": 4821,
        "edit_date": "2026-11-30T15:10:00Z", "text": "Edited text", "media": None,
        "detected_by": "event", "fetched_at": "2026-11-30T15:10:02Z"})  # fmt: skip
    add("edit_with_media_recheck", "edit with media found by recheck", {
        "v": 1, "kind": "edit", "chat_id": support.CHAT_ID, "msg_id": 4821,
        "edit_date": "2026-11-30T15:10:00Z", "text": "", "media": MEDIA_FULL,
        "detected_by": "recheck", "fetched_at": "2026-12-01T04:00:12Z"})  # fmt: skip
    add("edit_special_text", "controls and separators in an edit", {
        "v": 1, "kind": "edit", "chat_id": support.CHAT_ID, "msg_id": 1,
        "edit_date": "2026-11-30T15:10:00Z", "text": control_characters() + "\u2028\u2029\x85",
        "media": None, "detected_by": "event", "fetched_at": "2026-11-30T15:10:02Z"})  # fmt: skip
    for case_id, ids, by in (
        ("delete_single", [4822], "event"),
        ("delete_several", [4822, 4823, 4830], "recheck"),
        ("delete_empty_list", [], "event"),
        ("delete_unsorted_ids", [9, 3, 7], "event"),
    ):
        add(case_id, "delete record", {
            "v": 1, "kind": "delete", "chat_id": support.CHAT_ID, "msg_ids": ids,
            "detected_by": by, "fetched_at": "2026-12-01T04:00:12Z"})  # fmt: skip
    add("media_saved_basic", "media_saved record", {
        "v": 1, "kind": "media_saved", "chat_id": support.CHAT_ID, "msg_id": 4821,
        "file": "media/2026-11/4821.jpg", "fetched_at": "2026-11-30T15:04:20Z"})  # fmt: skip
    add("media_saved_unicode_name", "media_saved with a non-ASCII path", {
        "v": 1, "kind": "media_saved", "chat_id": support.CHAT_ID, "msg_id": 4821,
        "file": "media/2026-11/4821_" + support.RU_HELLO[:6] + ".jpg",
        "fetched_at": "2026-11-30T15:04:20Z"})  # fmt: skip
    return cases


def raw_case() -> dict[str, Any]:
    raw = {"z_first": 1, "a_second": {"y": [3, 2, 1], "b": None}, "text": "caf\u00e9 \u2028 \U0001f600"}
    return message_dict(text="raw kept", raw=raw)


def decode_lines() -> list[tuple[str, str, bytes, dict[str, Any]]]:
    base = message_dict(sender_id=555000111, text="Hello", link="https://t.me/example_group/4821")
    full = json.dumps(base, separators=(",", ":")).encode()

    def variant(**over: Any) -> bytes:
        return json.dumps({**base, **over}, separators=(",", ":")).encode()

    def without(*keys: str) -> bytes:
        return json.dumps({k: v for k, v in base.items() if k not in keys}, separators=(",", ":")).encode()

    core = {"strictness": "core"}
    extra = {"strictness": "python_extra"}
    cases: list[tuple[str, str, bytes, dict[str, Any]]] = [
        ("valid_message_roundtrip", "a normal line", full, core),
        ("date_plus_00_00", "+00:00 instead of Z", variant(date="2026-11-30T15:04:05+00:00"), core),
        ("date_fraction", "fractional seconds are dropped",
         variant(date="2026-11-30T15:04:05.987654Z", fetched_at="2026-11-30T15:04:09.5Z"), core),
        ("date_offset_east", "+03:00 converts to UTC", variant(date="2026-11-30T18:04:05+03:00"), core),
        ("date_offset_west_crossing_month", "-05:30 crosses a month end",
         variant(date="2026-11-30T20:00:00-05:30"), core),
        ("date_offset_in_every_date_field", "edit_date and fetched_at with offsets",
         variant(edit_date="2026-12-01T01:00:00+02:00", fetched_at="2026-12-01T00:00:00-01:00"), core),
        ("date_space_separator", "space instead of T", variant(date="2026-11-30 15:04:05+00:00"), extra),
        ("date_basic_format", "compact ISO 8601", variant(date="20261130T150405Z"), extra),
        ("optional_fields_missing", "only required keys",
         b'{"kind":"message","chat_id":-1001000000001,"msg_id":5,"date":"2026-11-30T15:04:05Z",'
         b'"fetched_at":"2026-11-30T15:04:09Z"}', core),
        ("text_null_becomes_empty", "text null", variant(text=None), core),
        ("unknown_fields_ignored", "extra keys are dropped on re-encode",
         variant(brand_new="x", nested={"a": 1}), core),
        ("schema_version_ignored", "v 2 still decodes", variant(v=2), core),
        ("duplicate_keys_last_wins", "the last msg_id wins",
         full.replace(b'"msg_id":4821', b'"msg_id":1,"msg_id":4821'), core),
        ("media_with_only_type", "media object with one key",
         variant(media={"type": "photo"}), core),
        ("missing_chat_id", "required key missing", without("chat_id"), core),
        ("missing_msg_id", "required key missing", without("msg_id"), core),
        ("missing_date", "required key missing", without("date"), core),
        ("missing_fetched_at", "required key missing", without("fetched_at"), core),
        ("missing_kind", "kind missing", without("kind"), core),
        ("null_chat_id", "chat_id null", variant(chat_id=None), core),
        ("string_msg_id_not_a_number", "msg_id not numeric", variant(msg_id="abc"), core),
        ("date_not_a_string", "date is a number", variant(date=5), core),
        ("date_garbage", "date is not a date", variant(date="yesterday"), core),
        ("media_not_an_object", "media is a string", variant(media="x"), core),
        ("media_without_type", "media lacks type", variant(media={"mime": "a/b"}), core),
        ("edit_valid", "an edit line", json.dumps({
            "v": 1, "kind": "edit", "chat_id": support.CHAT_ID, "msg_id": 1,
            "edit_date": "2026-11-30T15:10:00+01:00", "text": "t", "media": None,
            "detected_by": "event", "fetched_at": "2026-11-30T15:10:02Z"},
            separators=(",", ":")).encode(), core),  # fmt: skip
        ("edit_without_detected_by", "detected_by defaults to event", json.dumps({
            "kind": "edit", "chat_id": support.CHAT_ID, "msg_id": 1,
            "edit_date": "2026-11-30T15:10:00Z", "fetched_at": "2026-11-30T15:10:02Z"},
            separators=(",", ":")).encode(), core),  # fmt: skip
        ("delete_valid", "a delete line", json.dumps({
            "v": 1, "kind": "delete", "chat_id": support.CHAT_ID, "msg_ids": [3, 1, 2],
            "detected_by": "recheck", "fetched_at": "2026-12-01T04:00:12Z"},
            separators=(",", ":")).encode(), core),  # fmt: skip
        ("delete_without_msg_ids", "msg_ids missing", json.dumps({
            "kind": "delete", "chat_id": support.CHAT_ID, "fetched_at": "2026-12-01T04:00:12Z"},
            separators=(",", ":")).encode(), core),  # fmt: skip
        ("media_saved_valid", "a media_saved line", json.dumps({
            "v": 1, "kind": "media_saved", "chat_id": support.CHAT_ID, "msg_id": 4821,
            "file": "media/2026-11/4821.jpg", "fetched_at": "2026-11-30T15:04:20Z"},
            separators=(",", ":")).encode(), core),  # fmt: skip
        ("media_saved_without_file", "file missing", json.dumps({
            "kind": "media_saved", "chat_id": support.CHAT_ID, "msg_id": 4821,
            "fetched_at": "2026-11-30T15:04:20Z"}, separators=(",", ":")).encode(), core),  # fmt: skip
        ("unknown_kind", "a kind from a newer version", json.dumps({
            "v": 2, "kind": "reaction", "chat_id": support.CHAT_ID, "msg_id": 4821},
            separators=(",", ":")).encode(), core),  # fmt: skip
        ("kind_not_a_string", "kind is a number", variant(kind=1), core),
        ("not_json", "plain text", b"this is not json", core),
        ("truncated_json", "a cut write", full[: len(full) // 2], core),
        ("empty_object", "{}", b"{}", core),
        ("json_array_line", "an array of records", b"[" + full + b"]", core),
        ("json_empty_array", "[]", b"[]", core),
        ("json_null", "null", b"null", core),
        ("json_string", "a bare string", b'"message"', core),
        ("json_number", "a bare number", b"12345", core),
        ("empty_line", "no bytes", b"", core),
        ("utf8_bom_prefix", "BOM before the object", b"\xef\xbb\xbf" + full, core),
        ("invalid_utf8", "bytes that are not UTF-8", full.replace(b"Hello", b"He\xff\xfello"), core),
        ("lone_surrogate_escape", "text holds an escaped lone surrogate (Python-specific)",
         full.replace(b"Hello", b"a\\ud800b"), {"strictness": "python_extra"}),
        ("deeply_nested_value", "nesting of 3000 levels inside an unknown key",
         full[:-1] + b',"deep":' + b"[" * 3000 + b"]" * 3000 + b"}",
         {"strictness": "python_extra", "note": "Python decodes this; serde_json stops at depth 128. Either answer is fine as long as nothing panics."}),
    ]
    return cases


def event_rules() -> list[dict[str, Any]]:
    entries: list[tuple[str, dict[str, Any]]] = [
        ("message_uses_date", message_dict(date="2026-11-30T23:59:59Z", edit_date="2026-12-05T00:00:00Z",
                                           fetched_at="2027-01-01T00:00:00Z")),
        ("message_first_second_of_month", message_dict(date="2026-12-01T00:00:00Z")),
        ("message_last_second_of_year", message_dict(date="2026-12-31T23:59:59Z")),
        ("message_first_second_of_year", message_dict(date="2027-01-01T00:00:00Z")),
        ("message_offset_moves_month_back", message_dict(date="2026-12-01T00:30:00+03:00")),
        ("message_offset_moves_month_forward", message_dict(date="2026-11-30T22:30:00-03:00")),
        ("edit_uses_edit_date", {"v": 1, "kind": "edit", "chat_id": support.CHAT_ID, "msg_id": 77,
                                  "edit_date": "2026-12-01T00:00:00Z", "text": "x", "media": None,
                                  "detected_by": "event", "fetched_at": "2027-02-01T00:00:00Z"}),
        ("delete_uses_fetched_at_and_highest_id", {"v": 1, "kind": "delete", "chat_id": support.CHAT_ID,
                                                   "msg_ids": [5, 9, 7], "detected_by": "event",
                                                   "fetched_at": "2027-01-01T00:00:00Z"}),
        ("delete_without_ids_sorts_as_zero", {"v": 1, "kind": "delete", "chat_id": support.CHAT_ID,
                                              "msg_ids": [], "detected_by": "event",
                                              "fetched_at": "2026-06-15T12:00:00Z"}),
        ("media_saved_uses_fetched_at", {"v": 1, "kind": "media_saved", "chat_id": support.CHAT_ID,
                                         "msg_id": 12, "file": "media/2026-06/12.jpg",
                                         "fetched_at": "2026-06-30T23:59:59Z"}),
    ]  # fmt: skip
    from chatimport.records import record_event_date, record_from_dict, record_sort_id
    from chatimport.storage.layout import month_key

    rows: list[dict[str, Any]] = []
    for name, record in entries:
        parsed = record_from_dict(record)
        rows.append({
            "name": name,
            "input": record,
            "expected": {"month": month_key(record_event_date(parsed)), "sort_id": record_sort_id(parsed)},
        })  # fmt: skip
    return rows


def build(out: Any, version: str) -> int:
    from chatimport.records import record_from_dict, record_to_bytes
    from chatimport.storage.reader import decode_line

    records = support.FixtureSet(
        out,
        "records",
        "Record lines. `encode`: input record (on-disk key order, ISO dates) -> exact JSONL line. "
        "`decode`: raw line -> normalized record or null, plus the re-encoded line. "
        "`event_rules`: record -> month and sort id.",
        version,
    )
    for case_id, description, record, params in encode_cases():
        line = record_to_bytes(record_from_dict(record))
        records.case(
            case_id,
            "encode",
            description=description,
            params=params,
            input={"record": records.file(f"cases/{case_id}/input.json", support.json_bytes(record))},
            expected={"line": records.file(f"cases/{case_id}/expected.jsonl", line)},
        )
    raw = raw_case()
    records.case(
        "message_with_raw",
        "encode",
        description="Python writes `raw` last, keys in input order; the Rust writer never writes raw",
        params={"python_only": True},
        input={"record": records.file("cases/message_with_raw/input.json", support.json_bytes(raw))},
        expected={
            "line": records.file(
                "cases/message_with_raw/expected.jsonl", record_to_bytes(record_from_dict(raw))
            )
        },
    )
    for case_id, description, line, params in decode_lines():
        decoded = decode_line(line)
        reencoded: bytes | None = None if decoded is None else record_to_bytes(decoded)
        expected: dict[str, Any] = {
            "record": records.file(
                f"cases/decode_{case_id}/record.json",
                support.json_bytes(None if reencoded is None else json.loads(reencoded)),
            )
        }
        if reencoded is not None:
            expected["reencoded_line"] = records.file(f"cases/decode_{case_id}/reencoded.jsonl", reencoded)
        records.case(
            f"decode_{case_id}",
            "decode",
            description=description,
            params=params,
            input={"line": records.file(f"cases/decode_{case_id}/line.bin", line)},
            expected=expected,
        )
    records.case(
        "event_rules",
        "event_rules",
        description="record -> month key (UTC) and sort id (guide 6.1.3 and 6.4)",
        rows=event_rules(),
    )
    return records.finish()
