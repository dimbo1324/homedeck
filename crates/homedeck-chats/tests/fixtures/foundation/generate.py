"""Regenerates the *.jsonl and state_*.json references of this folder with ChatImport's own
code. Run from the root of a ChatImport checkout: PYTHONPATH=src python generate.py <this folder>.
The cases are mirrored, field for field, in tests/golden_records.rs and tests/golden_state.rs.
"""

import sys
import tempfile
from datetime import UTC, datetime
from pathlib import Path

from chatimport.records import (
    DeleteRecord,
    EditRecord,
    MediaInfo,
    MediaSavedRecord,
    MessageRecord,
    record_to_bytes,
)
from chatimport.storage.state import BackfillState, ChatState, ChunkInfo, save_state

out = Path(sys.argv[1])


def at(text: str) -> datetime:
    return datetime.fromisoformat(text).astimezone(UTC)


D = at("2026-11-30T15:04:05Z")
F = at("2026-11-30T15:04:09Z")
E = at("2026-11-30T15:10:00Z")

media_full = MediaInfo(
    type="document",
    mime="application/pdf",
    size=123456,
    duration=7,
    width=640,
    height=480,
    file_name='report "final".pdf',
    file="media/2026-11/4821.pdf",
)


def message(**kw):
    base = dict(chat_id=-1001234567890, msg_id=4821, date=D, fetched_at=F)
    base.update(kw)
    return MessageRecord(**base)


big = "".join(f"line {i}: \u043f\u0440\u0438\u0432\u0435\u0442 \"q\" \\ / \U0001f600\n" for i in range(3000))
assert len(big.encode()) > 100_000

records = {
    "message_full": message(
        text="Does any bank open an account without residency?",
        edit_date=E,
        sender_id=555000111,
        sender_name="Ana Gómez",
        sender_username="ana_g",
        reply_to_msg_id=4810,
        topic_id=12,
        grouped_id=987654321098765,
        forwarded=True,
        service="pin",
        link="https://t.me/c/1234567890/4821",
        media=media_full,
    ),
    "message_nulls": message(text="", media=MediaInfo(type="photo")),
    "message_unicode": message(
        text="\u041f\u0440\u0438\u0432\u0435\u0442, \u043c\u0438\u0440! \u00bfC\u00f3mo est\u00e1s, se\u00f1or? \U0001f600\U0001f468\u200d\U0001f469\u200d\U0001f467 \u05e9\u05dc\u05d5\u05dd \u0645\u0631\u062d\u0628\u0627 \u00e9\u00f1\u00fc \u4f60\u597d"
    ),
    "message_linebreaks": message(text="a\u2028b\u2029c\x85d\u2028\u2029\x85 end"),
    "message_controls": message(text="".join(chr(i) for i in range(32)) + "\x7f/\\\"~"),
    "message_big": message(text=big),
    "edit_full": EditRecord(
        chat_id=-1001234567890,
        msg_id=4821,
        edit_date=E,
        fetched_at=at("2026-11-30T15:10:02Z"),
        text="Edited \u2028 text",
        media=media_full,
        detected_by="recheck",
    ),
    "edit_nulls": EditRecord(
        chat_id=1, msg_id=2, edit_date=E, fetched_at=F, text="", media=None
    ),
    "delete": DeleteRecord(
        chat_id=-1001234567890,
        msg_ids=(4822, 4823),
        fetched_at=at("2026-12-01T04:00:12Z"),
        detected_by="recheck",
    ),
    "delete_empty": DeleteRecord(chat_id=5, msg_ids=(), fetched_at=F),
    "media_saved": MediaSavedRecord(
        chat_id=-1001234567890, msg_id=4821, file="media/2026-11/4821.jpg", fetched_at=F
    ),
}
for name, record in records.items():
    (out / f"{name}.jsonl").write_bytes(record_to_bytes(record))

S = at("2026-12-01T04:00:13Z")
states = {
    "state_empty": ChatState(
        chat_id=-1001234567890, title="Bancos Uruguay", username="bancos_uy", phase="live", updated_at=S
    ),
    "state_nulls": ChatState(chat_id=7, title="", username=None, phase="recover", updated_at=S),
    "state_full": ChatState(
        chat_id=-1001234567890,
        title="Bancos \u2028 \u00dcruguay \u041f\u0440\u0438\u0432\u0435\u0442 \U0001f600",
        username="bancos_uy",
        phase="live",
        updated_at=S,
        last_id=4823,
        floor_id=3000,
        floor_reason="deleted_by_hand",
        last_recheck_at=at("2026-12-01T04:00:12Z"),
        newest_date=D,
        backfill=BackfillState(done=True, head_id=4823, oldest_done_id=3100, started_at=at("2026-11-29T10:00:00Z")),
        chunks={
            "2026-11_002": ChunkInfo(5, 4300, 4823, 2000),
            "2026-10_001": ChunkInfo(1200, 3100, 4300, 812345),
            "2026-11_001": ChunkInfo(0, 0, 0, 0),
        },
    ),
}
with tempfile.TemporaryDirectory() as tmp:
    for name, state in states.items():
        save_state(Path(tmp), state)
        (out / f"{name}.json").write_bytes((Path(tmp) / "state.json").read_bytes())
