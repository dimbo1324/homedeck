"""Writes an invented chat into an archive folder, in the format the collector writes, to see
a running stack index and find it: python invented_archive.py C:/homedeck/data/archive"""

import json
import sys
from pathlib import Path

CHAT = -1009000000001
root = Path(sys.argv[1]) / "Smoke test group"
root.mkdir(parents=True, exist_ok=True)

TEXTS = {
    "2026-11_001": [
        ("2026-11-10T12:00:00Z", "Открыл новый счёт в банке, комиссия за перевод два процента"),
        ("2026-11-10T12:05:00Z", "А какие документы просили? Паспорт и адрес?"),
        ("2026-11-10T12:07:00Z", "Да, паспорт и подтверждение адреса, карта пришла через неделю"),
        ("2026-11-12T09:00:00Z", "La cédula de identidad vence en marzo, hay que renovar el trámite"),
    ],
    "2026-12_001": [
        ("2026-12-15T15:00:00Z", "Ищу квартиру в аренду, два месяца залога, центр города"),
        ("2026-12-15T15:10:00Z", "The bank account was opened in three days, no monthly fee"),
        ("2026-12-16T18:30:00Z", "Статья про налоги для резидентов: https://example.org/taxes"),
        ("2026-12-17T10:00:00Z", "Перевод из банка дошёл за час, комиссию вернули"),
    ],
}

number, chunks = 0, {}
for part, rows in TEXTS.items():
    lines, ids = [], []
    for date, text in rows:
        number += 1
        ids.append(number)
        lines.append(json.dumps({
            "v": 1, "kind": "message", "source": "telegram", "chat_id": CHAT, "msg_id": number,
            "date": date, "edit_date": None, "fetched_at": date, "sender_id": 700 + number % 3,
            "sender_name": None, "sender_username": None, "text": text,
            "reply_to_msg_id": number - 1 if number in (2, 3) else None, "topic_id": None,
            "grouped_id": None, "forwarded": False, "service": None, "link": None, "media": None,
        }, ensure_ascii=False))
    body = "".join(line + "\n" for line in lines)
    (root / f"{part}.jsonl").write_text(body, encoding="utf-8", newline="\n")
    chunks[part] = {"records": len(lines), "first_id": ids[0], "last_id": ids[-1], "bytes": len(body.encode())}

state = {
    "v": 1, "chat_id": CHAT, "title": "Smoke test group", "username": "smoke_test_group",
    "phase": "live", "last_id": number, "floor_id": 0, "floor_reason": None, "last_recheck_at": None,
    "newest_date": None,
    "backfill": {"done": True, "head_id": number, "oldest_done_id": 1, "started_at": None},
    "chunks": chunks, "updated_at": "2026-12-17T10:00:00Z",
}
(root / "state.json").write_text(json.dumps(state, ensure_ascii=False, indent=2), encoding="utf-8", newline="\n")
print(f"{number} messages in {root}")
