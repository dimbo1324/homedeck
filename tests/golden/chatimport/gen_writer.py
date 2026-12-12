"""The `writer` set: append, write_month and merge_month scenarios (guide 6.4, 7.5, 7.6)."""

from __future__ import annotations

import json
from dataclasses import replace
from typing import Any

import gen_crash
import gen_support as support

Step = tuple[str, str | None, list[Any]]


def when(index: int, month: str = "2026-11") -> str:
    return f"{month}-{1 + index // 24:02d}T{index % 24:02d}:00:00Z"


def nov(ids: Any, month: str = "2026-11") -> list[Any]:
    return [support.message(i, when(i, month)) for i in ids]


def raw_line(msg_id: int, date: str) -> bytes:
    data = {
        "v": 1, "kind": "message", "source": "telegram", "chat_id": support.CHAT_ID, "msg_id": msg_id,
        "date": date, "edit_date": None, "fetched_at": date, "sender_id": 9, "sender_name": None,
        "sender_username": None, "text": "raw message", "reply_to_msg_id": None, "topic_id": None,
        "grouped_id": None, "forwarded": False, "service": None, "link": None, "media": None,
        "raw": {"z": 1, "a": [1, 2.0, 1e5, None], "e": "caf\u00e9 \U0001f600", "n": {"b": 1, "a": 2}},
    }  # fmt: skip
    return (json.dumps(data) + "\n").encode("ascii")


def real_before(steps: list[Step], max_bytes: int = 1000) -> dict[str, bytes]:
    with support.scratch() as tmp:
        folder = tmp / "chat"
        support.build_chat_folder(folder, steps, max_bytes)
        return support.snapshot(folder)


def recovered(files: dict[str, bytes]) -> dict[str, bytes]:
    """The folder plus the `state.json` that ChatImport's own recovery derives from it."""
    from chatimport.storage.recover import recover_chat

    with support.scratch() as tmp:
        folder = support.load_tree(tmp / "chat", files)
        recover_chat(folder, now=support.NOW, fallback_chat_id=support.CHAT_ID, fallback_title=support.CHAT_TITLE)
        return support.snapshot(folder)


def without_chunks(files: dict[str, bytes]) -> dict[str, bytes]:
    from chatimport.storage.state import load_state, save_state

    with support.scratch() as tmp:
        folder = support.load_tree(tmp / "chat", files)
        state = load_state(folder)
        save_state(folder, replace(state, chunks={}))
        return support.snapshot(folder)


class Runner:
    def __init__(self, fixture: Any) -> None:
        self.fixture = fixture

    def run(
        self,
        case_id: str,
        description: str,
        steps: list[Step],
        *,
        before: dict[str, bytes] | None = None,
        max_bytes: int = 1000,
        strictness: str = "core",
        note: str | None = None,
        expect_parts: dict[str, int] | None = None,
    ) -> dict[str, bytes]:
        from chatimport.storage.state import load_state
        from chatimport.storage.writer import ChunkWriter, PartMissing

        fixture = self.fixture
        error: str | None = None
        with support.scratch() as tmp:
            folder = support.load_tree(tmp / "chat", before or {})
            writer = ChunkWriter(folder, max_bytes, support.FixedClock().now)
            state = load_state(folder) or support.fresh_state()
            try:
                for operation, month, records in steps:
                    if operation == "append":
                        state = writer.append(state, records)
                    elif operation == "write_month":
                        state = writer.write_month(state, month or "", records)
                    else:
                        state = writer.merge_month(state, month or "", records)
            except PartMissing:
                error = "part_missing"
            except ValueError as problem:
                if "parts" not in str(problem):
                    raise
                error = "too_many_parts"
            after = support.snapshot(folder)
        if expect_parts is not None:
            found = {
                month: len([n for n in after if n.startswith(month) and n.endswith(".jsonl")])
                for month in expect_parts
            }
            if found != expect_parts:
                raise RuntimeError(f"{case_id}: expected parts {expect_parts}, got {found}")
        step_params = []
        for number, (operation, month, records) in enumerate(steps, start=1):
            records_path = fixture.file(f"cases/{case_id}/step{number}.jsonl", support.lines_of(records))
            step_params.append({"op": operation, "month": month, "records": records_path})
        params: dict[str, Any] = {
            "max_chunk_bytes": max_bytes,
            "now": support.NOW_TEXT,
            "new_state_if_state_json_is_absent": {
                "chat_id": support.CHAT_ID,
                "title": support.CHAT_TITLE,
                "username": support.CHAT_USERNAME,
            },
            "steps": step_params,
            "strictness": strictness,
        }
        if note:
            params["note"] = note
        input_fields: dict[str, Any] = {"folder": None}
        if before:
            input_fields["folder"] = fixture.tree(f"cases/{case_id}/before", before)
        expected = {
            "folder": fixture.tree(f"cases/{case_id}/after", after) if after else None,
            "error": error,
        }
        fixture.case(case_id, "run_steps", description=description, params=params, input=input_fields, expected=expected)
        return after


def build(out: Any, version: str) -> int:
    fixture = support.FixtureSet(
        out,
        "writer",
        "ChunkWriter scenarios. `run_steps`: copy `input.folder` (null = empty folder) to a temporary folder, "
        "load its state.json (or, when absent, start from new_state(`params.new_state_if_state_json_is_absent`, now)), apply each step in order "
        "(`append` ignores `month`; `write_month` and `merge_month` take one month and message lines from the "
        "step's JSONL file), then compare every file of the folder with `expected.folder` (null = no files; "
        "empty directories do not count). `expected.error` is null, `part_missing` or `too_many_parts`; the "
        "folder after an error is what the Python code left behind.",
        version,
    )
    run = Runner(fixture).run
    nov_dec = [*nov(range(1, 4)), support.edit(2, when(30), "edited"), support.delete((3,), when(31))]
    run("append_new_chat_folder", "first records into a folder that does not exist", [("append", None, nov_dec)])

    mixed = [
        support.delete((10, 11), "2027-01-03T10:00:00Z", "recheck"),
        support.message(11, "2026-12-01T00:00:00Z"),
        support.edit(10, "2026-12-02T09:00:00Z", "edited later"),
        support.message(10, "2026-11-30T23:59:59Z"),
        support.media_saved(10, "media/2026-11/10.jpg", "2026-12-01T00:00:01Z"),
    ]
    run("append_month_boundary_and_event_dates", "records land in the month of their event date",
        [("append", None, mixed)], expect_parts={"2026-11": 1, "2026-12": 1, "2027-01": 1})  # fmt: skip

    run("append_tie_keeps_input_order", "equal sort ids keep the batch order (a message does not jump first)",
        [("append", None, [support.edit(5, when(40), "edit first"), support.message(5, when(5)),
                           support.media_saved(5, "media/2026-11/5.jpg", when(41))])],
        note="The guide (6.4) says a message sorts first on a tie; append does not do that, merge_month does.")  # fmt: skip

    run("append_extends_a_part_under_the_limit", "second batch goes to the same part",
        [("append", None, nov(range(1, 3))), ("append", None, nov(range(3, 5)))],
        max_bytes=10_000, expect_parts={"2026-11": 1})  # fmt: skip
    run("append_rolls_over_when_the_part_reached_the_limit", "a full part is closed, the next batch opens 002",
        [("append", None, nov(range(1, 4))), ("append", None, nov(range(4, 6))), ("append", None, nov(range(6, 7)))],
        max_bytes=1000, expect_parts={"2026-11": 2})  # fmt: skip
    run("append_never_splits_one_batch", "a batch larger than the limit stays in one part",
        [("append", None, nov(range(1, 11)))], max_bytes=500, expect_parts={"2026-11": 1})  # fmt: skip
    run("append_counts_a_part_missing_from_state", "state without chunk info: the existing file is scanned",
        [("append", None, nov(range(4, 6)))],
        before=without_chunks(real_before([("append", None, nov(range(1, 4)))], 10_000)), max_bytes=10_000)  # fmt: skip
    run("append_never_lowers_last_id_or_newest_date", "an older message does not move the markers back",
        [("append", None, [support.message(5, when(5))])],
        before=real_before([("append", None, [support.message(100, when(100))])], 10_000), max_bytes=10_000)  # fmt: skip

    lost = real_before([("append", None, nov(range(1, 4)))], 10_000)
    lost.pop("2026-11_001.jsonl")
    run("append_refuses_when_a_listed_part_was_deleted", "state lists the part, the file is gone",
        [("append", None, nov(range(4, 6)))], before=lost, max_bytes=10_000)  # fmt: skip
    run("append_part_missing_after_another_month_was_written", "the earlier month is already on disk when it raises",
        [("append", None, [*nov(range(50, 52), "2026-10"), *nov(range(4, 6))])],
        before=lost, max_bytes=10_000, strictness="python_extra",
        note="Python writes 2026-10 before it notices 2026-11 is missing and leaves state.json stale; "
        "a Rust writer may validate first. Only the error is the contract.")  # fmt: skip
    run("append_at_part_999_is_an_error", "last part is 999 and full",
        [("append", None, nov(range(1, 2)))],
        before={"2026-11_999.jsonl": support.lines_of(nov(range(1, 2)))}, max_bytes=100)  # fmt: skip

    run("write_month_sorts_and_keeps_the_first_duplicate", "ascending ids; the first occurrence of an id wins",
        [("write_month", "2026-11", [support.message(3, when(3)), support.message(1, when(1)),
                                     support.message(2, when(2), "first"), support.message(2, when(9), "second")])],
        max_bytes=10_000, expect_parts={"2026-11": 1})  # fmt: skip
    run("write_month_splits_into_parts", "twelve messages, several parts, no leftovers",
        [("write_month", "2026-11", nov(range(1, 13)))], max_bytes=1000)  # fmt: skip
    four_parts = real_before([("write_month", "2026-11", nov(range(1, 13))), ("write_month", "2026-10", nov(range(1, 3), "2026-10"))])
    run("write_month_replaces_many_parts_with_fewer", "surplus parts are deleted, other months untouched",
        [("write_month", "2026-11", nov(range(1, 4)))], before=four_parts, max_bytes=1000, expect_parts={"2026-11": 1, "2026-10": 1})  # fmt: skip
    run("write_month_replaces_one_part_with_many", "one existing part becomes several",
        [("write_month", "2026-11", nov(range(1, 13)))],
        before=real_before([("write_month", "2026-11", nov(range(1, 3)))]), max_bytes=1000)  # fmt: skip
    run("write_month_without_messages_changes_nothing", "an empty list is a no-op",
        [("write_month", "2026-11", [])], before=real_before([("append", None, nov(range(1, 3)))]), max_bytes=1000)  # fmt: skip
    run("write_month_over_999_parts_is_an_error", "more than 999 parts needed",
        [("write_month", "2026-11", [support.message(i, "2026-11-15T12:00:00Z", "", sender_id=None, sender_name=None,
                                                      sender_username=None, link=None) for i in range(1, 1001)])],
        max_bytes=1)  # fmt: skip

    existing = (
        support.lines_of([support.message(2, when(2)), support.message(5, when(5), "known"), support.edit(5, when(30), "e"),
                          support.delete((4,), when(31))])
        + b'{"v":2,"kind":"reaction","chat_id":-1001000000001,"msg_id":5,"emoji":"x"}\n'
        + b"this is not json\n"
        + raw_line(7, when(7))
        + support.lines_of([support.media_saved(5, "media/2026-11/5.jpg", when(32))])
    )
    interleave = recovered({"2026-11_001.jsonl": existing})
    new = [support.message(i, when(i)) for i in (1, 3, 4, 6, 8)] + [support.message(5, when(5), "replacement")]
    run("merge_month_interleaves_and_keeps_existing_bytes", "edits, deletes, raw, unknown kinds and junk survive; known ids are skipped",
        [("merge_month", "2026-11", new)], before=interleave, max_bytes=100_000)  # fmt: skip
    run("merge_month_message_sorts_before_other_kinds", "on equal ids a message precedes its edit",
        [("merge_month", "2026-11", [support.message(5, when(5))])],
        before=recovered({"2026-11_001.jsonl": support.lines_of([support.edit(5, when(30), "e"), support.message(6, when(6))])}),
        max_bytes=100_000)  # fmt: skip
    run("merge_month_nothing_new", "every id is already known",
        [("merge_month", "2026-11", nov(range(1, 3)))], before=real_before([("append", None, nov(range(1, 4)))], 10_000), max_bytes=10_000)  # fmt: skip
    run("merge_month_into_an_empty_month", "falls back to write_month",
        [("merge_month", "2026-11", nov(range(1, 4)))], before=real_before([("append", None, nov(range(1, 3), "2026-10"))]), max_bytes=10_000)  # fmt: skip
    run("merge_month_unparsable_line_keeps_its_place", "junk stays right after the line that preceded it",
        [("merge_month", "2026-11", nov([2]))],
        before=recovered({"2026-11_001.jsonl": support.lines_of(nov([1])) + b"{broken\n" + support.lines_of(nov([3]))}),
        max_bytes=100_000)  # fmt: skip
    run("merge_month_unparsable_first_line", "junk as the first line sorts before everything",
        [("merge_month", "2026-11", nov([1]))],
        before=recovered({"2026-11_001.jsonl": b"{broken\n" + support.lines_of(nov([2, 3]))}), max_bytes=100_000)  # fmt: skip
    messy = b"".join([
        support.lines_of(nov([2])).rstrip(b"\n") + b"\r\n", b"\r\n", b"   \n",
        b"  " + support.lines_of(nov([4])).rstrip(b"\n") + b" \t\r\n", support.lines_of(nov([6])).rstrip(b"\n"),
    ])  # fmt: skip
    run("merge_month_normalizes_line_endings_and_blank_lines", "CRLF, blanks and padding are stripped",
        [("merge_month", "2026-11", nov([3]))], before=recovered({"2026-11_001.jsonl": messy}), max_bytes=100_000)  # fmt: skip

    line_size = len(support.lines_of(nov([11])))
    run("merge_month_closes_a_part_when_it_reaches_the_limit", "size >= limit closes the part",
        [("merge_month", "2026-11", [support.message(i, when(i)) for i in (12, 14, 16, 18, 20)])],
        before=recovered({"2026-11_001.jsonl": support.lines_of(nov([11, 13, 15, 17, 19]))}),
        max_bytes=2 * line_size)  # fmt: skip

    base = real_before([("write_month", "2026-11", [support.message(i, when(i)) for i in range(1, 20, 2)]),
                        ("write_month", "2026-10", nov(range(1, 3), "2026-10"))])  # fmt: skip
    crashed = gen_crash.crash(base, "journal_written", "merge_month", "2026-11",
                              [support.message(i, when(i)) for i in range(2, 14, 2)], 1000)  # fmt: skip
    run("merge_month_finishes_an_interrupted_rewrite_first", "a journal from a killed process is replayed before merging",
        [("merge_month", "2026-11", [support.message(i, when(i)) for i in (30, 32)])], before=crashed, max_bytes=1000)  # fmt: skip
    run("write_month_finishes_an_interrupted_rewrite_first", "same for write_month",
        [("write_month", "2026-11", nov(range(40, 44)))], before=crashed, max_bytes=1000)  # fmt: skip
    return fixture.finish()
