"""The `recover` set: damaged chat folders before, recover_chat's result after (guide 7.6, 7.7)."""

from __future__ import annotations

import json
from dataclasses import replace
from typing import Any

import gen_crash
import gen_support as support
from gen_writer import nov, real_before, when

FOLDER = "example_group_-1001000000001"
RECOVER_NOW = "2026-12-02T08:30:00Z"


def two_months() -> dict[str, bytes]:
    return real_before(
        [
            ("append", None, [*nov(range(1, 5), "2026-10"), support.edit(2, when(30, "2026-10"), "edited")]),
            ("append", None, [*nov(range(10, 16)), support.delete((11,), when(40))]),
        ],
        10_000,
    )


def with_chunks(files: dict[str, bytes], change: Any) -> dict[str, bytes]:
    from chatimport.storage.state import load_state, save_state

    with support.scratch() as tmp:
        folder = support.load_tree(tmp / "chat", files)
        state = load_state(folder)
        save_state(folder, change(state))
        return support.snapshot(folder)


def without(files: dict[str, bytes], *names: str) -> dict[str, bytes]:
    return {name: data for name, data in files.items() if name not in names}


def build(out: Any, version: str) -> int:
    from chatimport.records import parse_dt
    from chatimport.storage.recover import recover_chat
    from chatimport.storage.state import ChunkInfo

    fixture = support.FixtureSet(
        out,
        "recover",
        "recover_chat on damaged chat folders. `recover_chat`: copy `input.folder` into a folder called "
        "`params.folder_name`, call recover_chat(folder, now=params.now, fallback_chat_id, fallback_title) "
        "and compare every file with `expected.folder`. `expected.error` is null or `no_chat_id` "
        "(nothing to rebuild a state from). Damaged folders marked in `params.how` were produced by killing "
        "a real ChunkWriter run (os._exit) unless the note says they were edited by hand.",
        version,
    )

    def case(
        case_id: str,
        description: str,
        before: dict[str, bytes],
        *,
        fallback_chat_id: int | None = support.CHAT_ID,
        fallback_title: str | None = support.CHAT_TITLE,
        how: str = "hand-made",
    ) -> dict[str, bytes]:
        error = None
        with support.scratch() as tmp:
            folder = support.load_tree(tmp / FOLDER, before)
            try:
                recover_chat(folder, now=parse_dt(RECOVER_NOW), fallback_chat_id=fallback_chat_id, fallback_title=fallback_title)
            except ValueError:
                error = "no_chat_id"
            after = support.snapshot(folder)
        fixture.case(
            case_id, "recover_chat", description=description,
            params={"now": RECOVER_NOW, "folder_name": FOLDER, "fallback_chat_id": fallback_chat_id,
                    "fallback_title": fallback_title, "how": how},
            input={"folder": fixture.tree(f"cases/{case_id}/before", before)},
            expected={"folder": fixture.tree(f"cases/{case_id}/after", after) if after else None, "error": error},
        )  # fmt: skip
        return after

    good = two_months()
    case("clean_folder_only_refreshes_updated_at", "nothing is wrong", good, how="writer output")

    def lie(state: Any) -> Any:
        return replace(state, chunks={k: ChunkInfo(99, 5, 7, v.bytes) for k, v in state.chunks.items()})

    case("size_match_is_trusted_without_reading", "a part whose size matches state.json is not read", with_chunks(good, lie))

    def wrong_size(state: Any) -> Any:
        return replace(state, chunks={k: ChunkInfo(99, 5, 7, v.bytes + 1) for k, v in state.chunks.items()})

    case("size_mismatch_triggers_a_rescan", "a different size means the part is scanned", with_chunks(good, wrong_size))

    nov_part = "2026-11_001.jsonl"
    head = good[nov_part]
    broken_tail = support.lines_of(nov([20]))[:-40]
    case("truncated_last_line_is_cut", "a cut write at the end", {**good, nov_part: head + broken_tail})
    case("valid_last_line_without_newline_gets_one", "the newline is added", {**good, nov_part: head + support.lines_of(nov([20])).rstrip(b"\n")})
    case("unknown_kind_last_line_without_newline_is_kept", "a JSON object of an unknown kind is kept",
         {**good, nov_part: head + b'{"v":2,"kind":"reaction","msg_id":3}'})  # fmt: skip
    case("array_last_line_is_cut", "a JSON array is not a record line", {**good, nov_part: head + b"[1,2,3]"})
    case("garbage_last_line_is_cut", "text at the end of a part", {**good, nov_part: head + b"not json at all"})
    case("broken_last_line_with_a_newline_is_cut", "a complete but unparsable last line is cut too",
         {**good, nov_part: head + b"{broken\n"})  # fmt: skip
    big = support.message(900, when(100), "x" * 80_000)
    big_line = support.lines_of([big])
    case("long_truncated_tail_beyond_the_read_window", "the broken last line is longer than 64 KiB",
         {**good, nov_part: head + big_line[:66_000]})  # fmt: skip
    case("long_valid_tail_without_newline_beyond_the_read_window", "the valid last line is longer than 64 KiB",
         {**good, nov_part: head + big_line.rstrip(b"\n")})  # fmt: skip

    parts_only = without(good, "state.json")
    case("missing_state_is_rebuilt_from_the_parts", "phase recover, floor = lowest first id", parts_only)
    case("broken_state_json_is_rebuilt", "unparsable state.json", {**parts_only, "state.json": b'{"v": 1,'})
    case("empty_state_json_is_rebuilt", "zero-byte state.json", {**parts_only, "state.json": b""})
    case("state_with_a_bom_is_read", "BOM before the JSON", {**good, "state.json": b"\xef\xbb\xbf" + good["state.json"]})
    edits_only = {"2026-11_001.jsonl": support.lines_of([support.edit(5, when(30), "e"), support.delete((6,), when(31))])}
    case("missing_state_without_messages_uses_the_fallbacks", "chat id and title come from the caller", edits_only,
         fallback_chat_id=-1001000000077, fallback_title="Fallback Title")  # fmt: skip
    case("missing_state_without_fallback_title_uses_the_folder_name", "title = folder name", edits_only, fallback_title=None)
    case("missing_state_without_any_chat_id_is_an_error", "nothing to rebuild from", edits_only, fallback_chat_id=None)

    case("a_part_deleted_by_hand_raises_the_floor", "state lists 2026-10_001 but it is gone", without(good, "2026-10_001.jsonl"))
    case("all_parts_deleted_raise_the_floor_to_last_id", "state lists parts, none exist", without(good, "2026-10_001.jsonl", nov_part))
    case("stale_temporary_files_are_removed", "dot-prefixed .tmp files go, others stay",
         {**good, ".state.json.tmp": b"{", ".2026-11_001.jsonl.tmp": b"x", ".x.tmp": b"", "notes.tmp": b"keep", ".keep": b""})  # fmt: skip

    traversal = dict(good)

    state_dict = json.loads(good["state.json"])
    state_dict["chunks"]["../x"] = {"records": 1, "first_id": 1, "last_id": 1, "bytes": 1}
    state_dict["chunks"]["/abs"] = {"records": 1, "first_id": 1, "last_id": 1, "bytes": 1}
    traversal["state.json"] = support.json_bytes(state_dict)
    case("chunk_keys_outside_the_folder_are_dropped", "path-like keys vanish from state.json", traversal)
    case("a_part_grown_behind_the_state_is_rescanned", "a record was appended by hand",
         {**good, nov_part: head + support.lines_of(nov([50]))})  # fmt: skip
    case("foreign_files_and_invalid_part_names_are_ignored", "only valid part names are parts",
         {**good, "2026-13_001.jsonl": b"{broken", "2026-11_000.jsonl": b"{broken", "notes.txt": b"hello", "media/2026-11/10.jpg": b"j"})  # fmt: skip
    middle = good[nov_part].split(b"\n")
    case("junk_inside_a_part_is_skipped_by_the_scan", "an unparsable middle line is not counted",
         {**without(good, "state.json"), nov_part: b"\n".join([middle[0], b"{broken", *middle[1:]])})  # fmt: skip

    base = real_before([("write_month", "2026-11", [support.message(i, when(i)) for i in range(1, 20, 2)]),
                        ("write_month", "2026-10", nov(range(1, 3), "2026-10"))])  # fmt: skip
    new_even = [support.message(i, when(i)) for i in range(2, 14, 2)]
    shrink = [support.message(i, when(i)) for i in range(1, 7)]
    plan = (
        ("crash_during_staging", "during_staging", "merge_month", new_even),
        ("crash_staged_without_journal", "staged_without_journal", "merge_month", new_even),
        ("crash_journal_written_nothing_moved", "journal_written", "merge_month", new_even),
        ("crash_after_the_first_rename", "after_first_rename", "merge_month", new_even),
        ("crash_before_the_journal_is_removed", "extras_deleted_journal_left", "write_month", shrink),
    )
    snapshots: dict[str, dict[str, bytes]] = {}
    for case_id, point, operation, records in plan:
        snapshots[point] = gen_crash.crash(base, point, operation, "2026-11", records, 1000)
        case(case_id, f"the process was killed at `{point}` during {operation}", snapshots[point], how=f"killed at {point}")
    journal = next(name for name in snapshots["journal_written"] if name.endswith(".commit.json"))
    case("crash_journal_is_unreadable", "journal replaced by garbage: it and the staged files are dropped",
         {**snapshots["journal_written"], journal: b"{not json"}, how="journal_written, then the journal was edited by hand")  # fmt: skip
    case("crash_journal_names_an_invalid_month", "journal with month 2026-13 is dropped",
         {**snapshots["journal_written"], journal: b'{"month": "2026-13", "parts": 2}'}, how="journal_written, then the journal was edited by hand")  # fmt: skip
    case("crash_journal_with_zero_parts", "journal with parts 0 is dropped",
         {**snapshots["journal_written"], journal: b'{"month": "2026-11", "parts": 0}'}, how="journal_written, then the journal was edited by hand")  # fmt: skip
    return fixture.finish()
