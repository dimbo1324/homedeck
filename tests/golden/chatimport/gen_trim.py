"""The `trim` set: percent trims, the previews and the disk trim (guide 7.8, 6.7)."""

from __future__ import annotations

import asyncio
from dataclasses import asdict
from typing import Any

import gen_support as support

CHAT_A = (support.CHAT_ID, "Example Group")
CHAT_B = (-1001000000002, "Other Chat")
CHAT_C = (-1001000000003, "Small Chat")


class NoWorkers:
    def all(self) -> list[Any]:
        return []

    def get(self, chat_id: int) -> None:
        return None


def msgs(chat_id: int, first: int, count: int, month: str, day: int = 3) -> list[Any]:
    return [
        support.message(first + i, f"{month}-{day:02d}T{10 + i % 12:02d}:{i // 12:02d}:00Z", chat_id=chat_id)
        for i in range(count)
    ]


def chat_files(chat: tuple[int, str], steps: list[Any], media: dict[str, bytes]) -> dict[str, bytes]:
    from chatimport.storage.layout import chat_folder_name

    chat_id, title = chat
    with support.scratch() as tmp:
        folder = tmp / "chat"
        support.build_chat_folder(folder, steps, 10**9, chat_id, title)
        files = support.snapshot(folder)
    files.update({f"media/{name}": data for name, data in media.items()})
    name = chat_folder_name(title, chat_id)
    return {f"{name}/{path}": data for path, data in files.items()}


def archive(with_log: bool = True) -> dict[str, bytes]:
    a = support.CHAT_ID
    september = [
        *msgs(a, 13, 7, "2026-09"),
        support.edit(15, "2026-09-04T10:00:00Z", "edited"),
        support.delete((14,), "2026-09-05T10:00:00Z", "recheck"),
    ]
    files = chat_files(
        CHAT_A,
        [("append", None, [*msgs(a, 1, 7, "2026-07"), *msgs(a, 8, 5, "2026-08"), *september, *msgs(a, 20, 4, "2026-10")])],
        {
            "2026-07/1.jpg": b"j1", "2026-07/2.jpg": b"j2", "2026-07/3.jpg": b"j3", "2026-07/3_1.png": b"p3",
            "2026-07/notes.txt": b"foreign file", "2026-08/8.jpg": b"j8", "2026-08/9.mp4": b"v9",
            "2026-09/13.jpg": b"j13", "2026-09/15.jpg": b"j15", "2026-09/17.jpg": b"j17", "2026-09/19.jpg": b"j19",
            "2026-10/20.jpg": b"j20",
        },
    )  # fmt: skip
    b = CHAT_B[0]
    files.update(chat_files(CHAT_B, [("append", None, [*msgs(b, 1, 3, "2026-08"), *msgs(b, 4, 3, "2026-09")])], {}))
    files.update(chat_files(CHAT_C, [("append", None, msgs(CHAT_C[0], 1, 3, "2026-11"))], {}))
    files["stray_folder_without_state/2026-11_001.jsonl"] = support.lines_of(msgs(-1001000000009, 1, 2, "2026-11"))
    files["_exports/example.json"] = b"[]\n"
    if with_log:
        files["_trim_log.jsonl"] = (
            b'{"when": "2026-11-01T00:00:00Z", "kind": "manual", "chat_id": -1, "pct": 25, "parts": [], '
            b'"records": 0, "bytes": 0, "reason": "manual_trim_25"}\n'
        )
    return dict(sorted(files.items()))


def report_json(report: Any) -> Any:
    return {
        "deleted_parts": [asdict(part) for part in report.deleted_parts],
        "trimmed_records": report.trimmed_records,
        "freed_bytes": report.freed_bytes,
        "per_chat": {str(chat_id): count for chat_id, count in sorted(report.per_chat.items())},
    }


def preview_json(preview: Any) -> Any:
    from chatimport.records import format_dt

    return {
        "pct": preview.pct,
        "records_deleted": preview.records_deleted,
        "parts_deleted": preview.parts_deleted,
        "bytes_freed": preview.bytes_freed,
        "chats": [
            {**asdict(chat), "oldest_after": None if chat.oldest_after is None else format_dt(chat.oldest_after)}
            for chat in preview.chats
        ],
    }


def build(out: Any, version: str) -> int:
    from chatimport.ports import ChatImportError
    from chatimport.trim import Trimmer, preview_percent

    fixture = support.FixtureSet(
        out,
        "trim",
        "Archive-root scenarios (the root holds chat folders, `_trim_log.jsonl`, `_exports`). "
        "`trim_percent`: run Trimmer.trim_percent(pct, chat_id) -> `expected.root` files and "
        "`expected.report` (deleted_parts, trimmed_records, freed_bytes, per_chat). "
        "`delete_oldest_part`: Trimmer.delete_oldest_part(protect_recent_days) -> `expected.root`, "
        "`expected.result` (the deleted part or null). `preview_percent`: read-only plan -> `expected.preview`. "
        "`expected.error` is null, `invalid_pct` or `unknown_chat`. Empty directories do not count; "
        "media files sit in `<chat folder>/media/<YYYY-MM>/`.",
        version,
    )
    base = archive()

    def case(case_id: str, operation: str, description: str, before: dict[str, bytes], **params: Any) -> None:
        pct = params.get("pct")
        chat_id = params.get("chat_id")
        protect = params.get("protect_recent_days")
        error = None
        result: Any = None
        with support.scratch() as tmp:
            root = support.load_tree(tmp / "archive", before)
            trimmer = Trimmer(root, NoWorkers(), clock=support.FixedClock(), max_chunk_bytes=10**9)  # type: ignore[arg-type]
            expected: dict[str, Any] = {}
            try:
                if operation == "trim_percent":
                    result = report_json(asyncio.run(trimmer.trim_percent(pct, chat_id)))
                    expected["report"] = fixture.file(f"cases/{case_id}/report.json", support.json_bytes(result))
                elif operation == "delete_oldest_part":
                    part = asyncio.run(trimmer.delete_oldest_part(protect))
                    result = None if part is None else asdict(part)
                    expected["result"] = fixture.file(f"cases/{case_id}/result.json", support.json_bytes(result))
                else:
                    result = preview_json(preview_percent(root, pct, chat_id))
                    expected["preview"] = fixture.file(f"cases/{case_id}/preview.json", support.json_bytes(result))
            except ValueError:
                error = "invalid_pct"
            except ChatImportError:
                error = "unknown_chat"
            after = support.snapshot(root)
        expected["error"] = error
        expected["root"] = fixture.tree(f"cases/{case_id}/after", after) if operation != "preview_percent" else None
        params = {**params, "now": support.NOW_TEXT, "max_chunk_bytes": 10**9}
        fixture.case(
            case_id, operation, description=description, params=params,
            input={"root": fixture.tree(f"cases/{case_id}/before", before)}, expected=expected,
        )  # fmt: skip

    for pct in (25, 50, 75):
        case(f"trim_{pct}_all_chats", "trim_percent", f"{pct}% of every chat; media of removed messages goes", base, pct=pct, chat_id=None)
        case(f"preview_{pct}_all_chats", "preview_percent", f"what a {pct}% trim would do", base, pct=pct, chat_id=None)
    case("trim_50_one_chat", "trim_percent", "only the named chat is cut", base, pct=50, chat_id=CHAT_B[0])
    case("preview_25_one_chat", "preview_percent", "preview for one chat", base, pct=25, chat_id=CHAT_A[0])
    case("trim_without_a_previous_log", "trim_percent", "the log file is created", archive(with_log=False), pct=25, chat_id=None)
    small = {k: v for k, v in base.items() if "other_chat" not in k and "example_group" not in k}
    case("trim_target_rounds_to_zero", "trim_percent", "3 records at 25% is a target of 0: nothing changes", small, pct=25, chat_id=None)
    case("trim_rejects_an_unsupported_percent", "trim_percent", "only 25, 50 and 75 exist", base, pct=10, chat_id=None)
    case("trim_unknown_chat", "trim_percent", "a chat id with no folder", base, pct=25, chat_id=-42)

    case("disk_trim_deletes_the_oldest_part", "delete_oldest_part", "oldest eligible part across chats, media included", base, protect_recent_days=30)
    recent = {k: v for k, v in base.items() if "small_chat" in k or k.startswith("_")}
    case("disk_trim_spares_the_last_30_days", "delete_oldest_part", "only recent parts: nothing is deleted", recent, protect_recent_days=30)
    case("disk_trim_with_no_protection", "delete_oldest_part", "protect_recent_days 0 makes recent parts eligible", recent, protect_recent_days=0)
    straddle = chat_files(
        CHAT_A,
        [("append", None, [support.message(1, "2026-11-01T01:00:00Z"), support.message(2, "2026-11-20T10:00:00Z")])],
        {},
    )
    case("disk_trim_spares_a_part_that_reaches_the_cutoff", "delete_oldest_part", "first message is old, the last one is not", straddle, protect_recent_days=30)
    return fixture.finish()
