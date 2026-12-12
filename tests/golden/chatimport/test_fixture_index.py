"""Self-check of the generated fixtures: every file an index points to exists, nothing is orphaned.

Run: python -m unittest discover -s tests/golden/chatimport -p "test_fixture_index.py"
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path
from typing import Any

FIXTURES = Path(__file__).resolve().parent / "fixtures"
PATH_FIELDS_SKIPPED = {"error", "names", "report_inline"}


def referenced(case: dict[str, Any]) -> set[str]:
    paths: set[str] = set()
    for field in ("input", "expected"):
        value = case.get(field)
        if isinstance(value, dict):
            paths.update(v for k, v in value.items() if isinstance(v, str) and k not in PATH_FIELDS_SKIPPED)
    for step in case.get("params", {}).get("steps", []):
        paths.add(step["records"])
    return paths


class FixtureIndexTest(unittest.TestCase):
    def test_every_reference_exists_and_no_file_is_orphaned(self) -> None:
        indexes = sorted(FIXTURES.glob("*/index.json"))
        self.assertTrue(indexes, "run generate_reference.py first")
        for index in indexes:
            folder = index.parent
            data = json.loads(index.read_text(encoding="utf-8"))
            self.assertEqual(data["set"], folder.name)
            seen: set[str] = {"index.json"}
            ids: set[str] = set()
            for case in data["cases"]:
                self.assertNotIn(case["id"], ids)
                ids.add(case["id"])
                for rel in referenced(case):
                    target = folder / rel
                    self.assertTrue(target.exists(), f"{folder.name}/{rel} is missing")
                    if target.is_dir():
                        seen.update(p.relative_to(folder).as_posix() for p in target.rglob("*") if p.is_file())
                    else:
                        seen.add(rel)
            on_disk = {p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file()}
            self.assertEqual(on_disk - seen, set(), f"{folder.name}: files no case refers to")

    def test_indexes_are_plain_ascii_json(self) -> None:
        for path in FIXTURES.glob("*/index.json"):
            raw = path.read_bytes()
            raw.decode("ascii")
            json.loads(raw)
            self.assertTrue(raw.endswith(b"\n"), path)


if __name__ == "__main__":
    unittest.main()
