"""Interrupted month rewrites, produced by really killing a child process.

The child runs ChatImport's own `ChunkWriter` on a copy of a chat folder and ends itself with
`os._exit` at a chosen point (no `finally`, no cleanup), so the folder is left exactly as a
crash would leave it. Recovery fixtures start from these folders.
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path
from typing import Any

import gen_support as support

POINTS = (
    "during_staging",
    "staged_without_journal",
    "journal_written",
    "after_first_rename",
    "extras_deleted_journal_left",
)

CHILD = r"""
import os, sys
from datetime import UTC, datetime
from pathlib import Path

sys.dont_write_bytecode = True
source, folder, point, operation, month, max_bytes, records_file = sys.argv[1:8]
sys.path.insert(0, source)

from chatimport.records import record_from_line
from chatimport.storage import month_commit, writer as writer_module
from chatimport.storage.state import load_state
from chatimport.storage.writer import ChunkWriter

KILLED = 3
real_atomic = writer_module.atomic_write_bytes
real_replace = month_commit.replace_file
real_unlink = month_commit.unlink_file
calls = {"staged": 0, "replace": 0}


def atomic(path, data, **kwargs):
    name = Path(path).name
    if point == "staged_without_journal" and name.endswith(".commit.json"):
        os._exit(KILLED)
    if point == "during_staging" and name.endswith(".jsonl.new"):
        calls["staged"] += 1
        if calls["staged"] == 2:
            os._exit(KILLED)
    real_atomic(path, data, **kwargs)


def replace(source_path, target):
    calls["replace"] += 1
    if point == "after_first_rename" and calls["replace"] == 2:
        os._exit(KILLED)
    real_replace(source_path, target)


def unlink(path, **kwargs):
    if point == "extras_deleted_journal_left" and Path(path).name.endswith(".commit.json"):
        os._exit(KILLED)
    real_unlink(path, **kwargs)


def finish(*args, **kwargs):
    os._exit(KILLED)


writer_module.atomic_write_bytes = atomic
month_commit.replace_file = replace
month_commit.unlink_file = unlink
if point == "journal_written":
    month_commit.finish_commit = finish

records = [
    record_from_line(line)
    for line in Path(records_file).read_bytes().decode("utf-8").splitlines()
    if line
]
now = datetime(2026, 12, 1, 4, 0, 13, tzinfo=UTC)
chunk_writer = ChunkWriter(Path(folder), int(max_bytes), lambda: now)
state = load_state(Path(folder))
if operation == "merge_month":
    chunk_writer.merge_month(state, month, records)
else:
    chunk_writer.write_month(state, month, records)
sys.exit(0)
"""


def crash(
    base_files: dict[str, bytes],
    point: str,
    operation: str,
    month: str,
    records: list[Any],
    max_chunk_bytes: int,
) -> dict[str, bytes]:
    """The folder left behind when the process dies at `point` during `operation`."""
    with support.scratch() as tmp:
        folder = support.load_tree(tmp / "chat", base_files)
        records_file = tmp / "records.jsonl"
        records_file.write_bytes(support.lines_of(records))
        env = {**os.environ, "PYTHONDONTWRITEBYTECODE": "1"}
        result = subprocess.run(  # noqa: S603
            [
                sys.executable,
                "-I",
                "-c",
                CHILD,
                str(support.SOURCE / "src"),
                str(folder),
                point,
                operation,
                month,
                str(max_chunk_bytes),
                str(records_file),
            ],
            capture_output=True,
            env=env,
            check=False,
        )
        if result.returncode != 3:
            raise RuntimeError(
                f"crash point {point} was not reached (exit {result.returncode}): "
                f"{result.stderr.decode(errors='replace')}"
            )
        return support.snapshot(folder)
