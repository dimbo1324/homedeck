"""The `state` set: `state.json` bytes and tolerant reading (guide section 6.5)."""

from __future__ import annotations

import json
from typing import Any

import gen_support as support


def state_dict(**over: Any) -> dict[str, Any]:
    base: dict[str, Any] = {
        "v": 1,
        "chat_id": support.CHAT_ID,
        "title": support.CHAT_TITLE,
        "username": support.CHAT_USERNAME,
        "phase": "live",
        "last_id": 0,
        "floor_id": 0,
        "floor_reason": None,
        "last_recheck_at": None,
        "newest_date": None,
        "backfill": {"done": False, "head_id": 0, "oldest_done_id": 0, "started_at": None},
        "chunks": {},
        "updated_at": "2026-12-01T04:00:13Z",
    }
    base.update(over)
    return base


def chunk(records: int, first: int, last: int, size: int) -> dict[str, int]:
    return {"records": records, "first_id": first, "last_id": last, "bytes": size}


def many_chunks() -> dict[str, Any]:
    keys = [f"2026-{month:02d}_{part:03d}" for month in range(1, 13) for part in (1, 2)]
    keys.sort(key=lambda key: (hash_free(key), key))
    return {key: chunk(100 + i, 1000 * i + 1, 1000 * i + 999, 50000 + i) for i, key in enumerate(keys)}


def hash_free(key: str) -> int:
    return sum(ord(c) * (index + 3) for index, c in enumerate(key)) % 7


def encode_cases() -> list[tuple[str, str, dict[str, Any]]]:
    unicode_title = (
        f"{support.RU_HELLO} / {support.ES_TEXT} / {support.EMOJI_TEXT} / "
        'q"b\\s\u2028\u2029\x85\x01\x7f/'
    )
    cases = [
        ("minimal", "new chat, all optional fields null, no parts", state_dict(phase="head_backfill")),
        ("live_full", "the guide example", state_dict(
            last_id=4823, floor_id=0, last_recheck_at="2026-12-01T04:00:12Z",
            newest_date="2026-11-30T15:04:05Z", title="Bancos Uruguay", username="bancos_uy",
            backfill={"done": False, "head_id": 4823, "oldest_done_id": 3100,
                      "started_at": "2026-11-29T10:00:00Z"},
            chunks={"2026-10_001": chunk(1200, 3100, 4300, 812345)},
        )),  # fmt: skip
        ("many_chunks_unsorted_input", "24 parts given in scrambled key order", state_dict(
            last_id=99999, chunks=many_chunks())),  # fmt: skip
        ("unicode_title", "non-ASCII, separators, controls and quotes in the title",
         state_dict(title=unicode_title)),  # fmt: skip
        ("empty_and_null_title", "title null becomes an empty string", state_dict(title=None)),
        ("username_null", "channel without a public name", state_dict(username=None)),
        ("floor_reason_set", "floor raised by a manual delete", state_dict(
            floor_id=3100, floor_reason="manual_delete")),  # fmt: skip
        ("large_integers", "ids beyond 2^53", state_dict(
            chat_id=-1009007199254740993, last_id=9007199254740993, floor_id=9007199254740995,
            chunks={"2026-11_001": chunk(1, 9007199254740993, 9007199254740993, 9007199254740999)},
            backfill={"done": True, "head_id": 9007199254740993, "oldest_done_id": 1,
                      "started_at": "2026-11-29T10:00:00Z"})),  # fmt: skip
        ("dates_with_offsets_become_utc", "input dates with offsets are written as Z", state_dict(
            last_recheck_at="2026-12-01T07:00:12+03:00", newest_date="2026-11-30T15:04:05.9Z",
            updated_at="2026-12-01T04:00:13+00:00")),  # fmt: skip
        ("invalid_chunk_keys_are_dropped", "keys that are not part names disappear", state_dict(
            chunks={"../x": chunk(1, 1, 1, 1), "/abs": chunk(1, 1, 1, 1),
                    "2026-13_001": chunk(1, 1, 1, 1), "2026-11_000": chunk(1, 1, 1, 1),
                    "2026-11_001": chunk(3, 5, 9, 700)})),  # fmt: skip
        ("backfill_missing_uses_defaults", "no backfill key", {
            k: v for k, v in state_dict().items() if k != "backfill"}),  # fmt: skip
    ]
    for phase in ("recover", "head_backfill", "catch_up", "live", "paused", "no_access"):
        cases.append((f"phase_{phase}", "each phase", state_dict(phase=phase)))
    return cases


def load_cases() -> list[tuple[str, str, bytes | None, dict[str, Any]]]:
    def dump(data: object) -> bytes:
        return json.dumps(data).encode("utf-8")

    valid = state_dict(last_id=10, chunks={"2026-11_001": chunk(2, 1, 10, 500)})
    required = {k: valid[k] for k in ("chat_id", "phase", "updated_at")}
    core = {"strictness": "core"}
    return [
        ("valid", "a normal file", dump(valid), core),
        ("utf8_bom", "a BOM before the object", b"\xef\xbb\xbf" + dump(valid), core),
        ("only_required_keys", "everything else defaults", dump(required), core),
        ("backfill_and_chunks_null", "null containers default", dump({**required, "backfill": None, "chunks": None}), core),
        ("unknown_phase_is_kept", "Python keeps any phase string", dump({**required, "phase": "weird"}), {"strictness": "python_extra"}),
        ("version_two", "v is read, not checked", dump({**valid, "v": 2}), core),
        ("unknown_keys_dropped", "extra keys vanish", dump({**valid, "future": {"a": 1}}), core),
        ("dates_with_offsets", "offsets and fractions become UTC seconds", dump(
            {**valid, "updated_at": "2026-12-01T07:00:13.250+03:00", "newest_date": "2026-11-30T15:04:05+00:00"}), core),
        ("chunk_keys_outside_the_folder", "path-like keys are dropped", dump({**valid, "chunks": {
            "../x": chunk(1, 1, 1, 1), "a/2026-11_001": chunk(1, 1, 1, 1), "C:\\x": chunk(1, 1, 1, 1),
            "2026-11_001": chunk(2, 1, 10, 500), "2026-12_002": chunk(1, 11, 11, 90)}}), core),
        ("chunk_with_a_missing_field", "a chunk lacking bytes breaks the whole file", dump({**valid, "chunks": {
            "2026-11_001": {"records": 1, "first_id": 1, "last_id": 1}}}), core),
        ("missing_chat_id", "required key", dump({k: v for k, v in valid.items() if k != "chat_id"}), core),
        ("missing_phase", "required key", dump({k: v for k, v in valid.items() if k != "phase"}), core),
        ("missing_updated_at", "required key", dump({k: v for k, v in valid.items() if k != "updated_at"}), core),
        ("updated_at_garbage", "not a date", dump({**valid, "updated_at": "later"}), core),
        ("broken_json", "unterminated", b'{"v": 1, "chat_id": ', core),
        ("empty_file", "zero bytes", b"", core),
        ("json_array", "not an object", b"[]", core),
        ("json_null", "not an object", b"null", core),
        ("invalid_utf8", "bytes that are not UTF-8", b'{"title": "\xff\xfe"}', core),
        ("no_file", "folder without state.json", None, core),
    ]


def build(out: Any, version: str) -> int:
    from chatimport.storage.state import ChatState, load_state, save_state

    fixture = support.FixtureSet(
        out,
        "state",
        "state.json. `encode`: input state (on-disk shape) -> exact bytes of save_state. "
        "`load`: a folder holding state.json (or nothing) -> normalized state or null.",
        version,
    )
    for case_id, description, data in encode_cases():
        with support.scratch() as tmp:
            save_state(tmp / "chat", ChatState.from_dict(data))
            written = (tmp / "chat" / "state.json").read_bytes()
        fixture.case(
            f"encode_{case_id}",
            "encode",
            description=description,
            input={"state": fixture.file(f"cases/encode_{case_id}/input.json", support.json_bytes(data))},
            expected={"state_json": fixture.file(f"cases/encode_{case_id}/state.json", written)},
        )
    for case_id, description, content, params in load_cases():
        files = {"2026-11_001.jsonl": b""} if content is None else {"state.json": content}
        folder_rel = fixture.tree(f"cases/load_{case_id}/folder", files)
        with support.scratch() as tmp:
            folder = support.load_tree(tmp / "chat", files)
            state = load_state(folder)
        normalized = None if state is None else state.to_dict()
        fixture.case(
            f"load_{case_id}",
            "load",
            description=description,
            params=params,
            input={"folder": folder_rel},
            expected={"state": fixture.file(f"cases/load_{case_id}/state.normalized.json", support.json_bytes(normalized))},
        )
    return fixture.finish()
