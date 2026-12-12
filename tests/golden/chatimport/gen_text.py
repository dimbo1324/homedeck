"""The `layout`, `textnorm` and `refs` sets: names, text keys and reference parsing."""

from __future__ import annotations

import unicodedata
from typing import Any

import gen_support as support

TABLE_LOWER = [chr(code) for code in range(0x430, 0x450)] + [
    chr(code) for code in (0x451, 0x456, 0x457, 0x454, 0x491, 0x45E, 0xDF, 0xF8, 0x142, 0xE6, 0x153, 0x111, 0xFE, 0xF0)
]
SWEEP_RANGES = (
    (0x20, 0x7F), (0xA0, 0x250), (0x300, 0x370), (0x370, 0x400), (0x400, 0x530),
    (0x1E00, 0x1F00), (0x2000, 0x2070), (0x2100, 0x2150), (0xFB00, 0xFB07), (0xFF01, 0xFF5F),
)  # fmt: skip


def slug_inputs() -> list[str]:
    inputs: list[str] = []
    for letter in TABLE_LOWER:
        inputs.append(letter)
        if letter.upper() != letter:
            inputs.append(letter.upper())
    inputs += [f"{letter.upper()}{letter}" for letter in TABLE_LOWER if len(letter.upper()) == 1]
    inputs += [
        "", " ", "Example Group", "example-group", "Example   Group!!", "__Example__", "--Example--",
        "_-_x_-_", "a" * 39 + "b" + "c" * 10, "a" * 38 + "_" + "b" * 10, "a" * 39 + "-" + "b",
        "a" * 41, "x" * 40 + "_", "\U0001f600", "\U0001f600 abc \U0001f600", "!!!", "@#$%^&*()",
        "caf\u00e9 \u00d1and\u00fa", "cafe\u0301 n\u0303", "\u00c5ngstr\u00f6m", "\u0391\u03b8\u03ae\u03bd\u03b1",
        "\u4e2d\u6587\u7fa4", "\u05e9\u05dc\u05d5\u05dd", "Stra\u00dfe \u00d8re \u0141\u00f3d\u017a \u00c6on \u0152uvre \u0110ino \u00de\u00f3r \u00d0",
        support.RU_HELLO, "\u0416\u0416 \u0429\u0451 \u042a\u044b\u042c", "\u0407\u0436\u0430\u043a \u0404\u0432\u0440\u043e\u043f\u0430 \u0490",
        "\u040e\u043b\u0430\u0434\u0437\u0456\u043c\u0456\u0440", "\u0418\u0439", "\u0438\u0306", "A\tB\nC", "name.with.dots",
        "UPPER lower 123", "1234567890", "\u2460\u2461 \u2122 \u00b2", "\ufb01nd", "\uff21\uff22\uff23 \uff11\uff12",
        "\u0130stanbul", "\u1e9e", "ab" * 30, "-" * 50, "a-" * 30,
    ]  # fmt: skip
    return inputs


def fold_inputs() -> list[str]:
    return [
        "", " ", "Hello", "  Hello   World  ", "HELLO", "Stra\u00dfe", "\u1e9e", "\u03a3\u03af\u03c3\u03c5\u03c6\u03bf\u03c2 \u03c2 \u03a3",
        "\u0130stanbul", "I\u0307", "\ufb01", "\u00c5", "A\u030a", "e\u0301", "\u00e9", "n\u0303", "\u00d1",
        "\u0438\u0306", "\u0419", "\u0401\u0436", "\u0451", support.RU_HELLO, support.ES_TEXT, support.EMOJI_TEXT,
        "a\tb\nc\rd\x0be\x0cf", "a\x1cb\x1dc\x1ed\x1fe", "a\x85b", "a\xa0b", "a\u1680b", "a\u2000b\u2001c\u2003d\u200ae",
        "a\u2028b\u2029c", "a\u202fb\u205fc\u3000d", "a\u200bb\u2060c\ufeffd", "a\u180eb", "\u00ad", "x\u00ady",
        "\u01c5", "\u2126", "\u212a", "\u0345", "\u1fbe", "\u03d0\u03d1\u03d5\u03d6",
        "\U0001f600 Abc", "\U00010400", "\U0001d400", "\x00a\x00", "\u202eRTL\u202c",
    ]  # fmt: skip


def search_inputs() -> list[str]:
    return fold_inputs() + [
        "cafe", "caf\u00e9", "CAF\u00c9", "cafe\u0301", "\u00d1and\u00fa", "\u0401\u0436\u0438\u043a", "\u0435\u0436\u0438\u043a",
        "\u0439\u043e\u0434", "\u0438\u0306 \u0438", "\u0457", "\u0456\u0308", "\u0410\u0306", "\u0430\u0301",
        "\u0391\u03b8\u03ae\u03bd\u03b1", "\u03ac", "a\u0301 \u0301", "\u0301 a", " \u0301", "\u0438 \u0306", "\u0438\u0306\u0306",
        "\u0438\u0301\u0306", "a\u0306\u0438\u0306", "\u00e9\u0438\u0306", "\u0451\u0306", "\u0401\u0301",
        "x\u200d\u0301y", "\u0e01\u0e34", "\u0915\u093f", "\u064e\u0627", "a\x00b", "\x00", "\u00c5ngstr\u00f6m",
        "\u1ea0\u1eb7", "\u0153uvre \u00e6", "\u00df \u1e9e \u00fe \u00f0", "\u0141\u00f3d\u017a", "\u0111",
    ]  # fmt: skip


def sweep_chars() -> list[str]:
    return [chr(code) for low, high in SWEEP_RANGES for code in range(low, high) if code not in range(0xD800, 0xE000)]


REF_INPUTS = [
    "https://t.me/example_group", "http://t.me/example_group", "t.me/example_group",
    "telegram.me/example_group", "www.t.me/example_group", "https://www.telegram.me/Example_Group",
    "HTTPS://T.ME/Example_Group/123?x=1#frag", "https://t.me/example_group/", "t.me/example_group?start=a",
    "t.me/example_group#top", "  https://t.me/example_group  ", "@example_group", "@Example_Group",
    "@abc", "@ab", "@a_very_long_username_over_thirty_two_chars", "@" + "a" * 32, "@" + "a" * 33,
    "@1abc", "@_abc", "@abc!", "@", "@@abc", "https://t.me/ab", "https://t.me/1abc", "https://t.me/a-b-c",
    "t.me/+AbCdEfGh123", "https://t.me/+AbCdEfGh123", "https://t.me/+AbCdEfGh123/extra", "t.me/+", "t.me/+a",
    "t.me/joinchat/AbCdEfGh123", "T.ME/JoinChat/AbCdEfGh123", "t.me/joinchat/", "t.me/joinchat", "t.me/joinchat/ab?x=1",
    "t.me/c/1234567890/55", "https://t.me/c/1234567890", "t.me/c/1", "t.me/c/12abc/5", "t.me/c/", "t.me/c",
    "t.me/s/example_group", "t.me/", "t.me", "https://t.me/example_group/c/5",
    "-1001234567890", "-123", "42", "0", "-0", "+5", "007", "- 5", "12 34", "1e3", "-1001234567890123456789",
    "\u0661\u0662\u0663", "-\u0661\u0662\u0663", "t.me/c/\u0661\u0662\u0663",
    "Example Group", "example_group", "Example_Group", "e\u0301cole", "\u00e9cole", "Caf\u00e9 \u00d1and\u00fa",
    support.RU_HELLO, "", "   ", "https://example.com/example_group", "https://t.me.evil.example/abc",
    "ftp://t.me/example_group", "tg://resolve?domain=example_group", "t.me/example group", "t.me/%D0%B0bc",
    "t.me/\u0430\u0431\u0432", "@\u0430\u0431\u0432",
]  # fmt: skip


def build_layout(out: Any, version: str) -> int:
    from chatimport.storage.layout import (
        chat_folder_name, find_chat_folder, iter_chat_folders, list_parts, month_key,
        parse_part_name, part_file_name, part_key, slugify,
    )  # fmt: skip
    from chatimport.records import parse_dt

    fixture = support.FixtureSet(
        out,
        "layout",
        "Names on disk. Table cases carry `rows`; tree cases point to a `root` or `folder` and list the "
        "expected names. Folder trees hold only the files named in the tree.",
        version,
    )
    fixture.case("slugify", "slugify", rows=[{"input": s, "expected": slugify(s)} for s in slug_inputs()])
    fixture.case("chat_folder_name", "chat_folder_name", rows=[
        {"input": {"name": name, "chat_id": chat_id}, "expected": chat_folder_name(name, chat_id)}
        for name, chat_id in (("Example Group", -1001000000001), ("", 42), (support.RU_HELLO, -100123), ("!!!", 7))
    ])  # fmt: skip
    names = [
        "2026-11_001.jsonl", "2026-11_999.jsonl", "2026-11_000.jsonl", "2026-11_1000.jsonl", "2026-11_01.jsonl",
        "2026-13_001.jsonl", "2026-00_001.jsonl", "2026-12_001.jsonl", "2026-01_001.jsonl", "0000-01_001.jsonl",
        "9999-12_999.jsonl", "2026-1_001.jsonl", "26-11_001.jsonl", "2026-11_001.JSONL", "2026-11_001.jsonl.new",
        ".2026-11_001.jsonl.new", ".2026-11_001.jsonl.tmp", "2026-11_001.jsonl ", " 2026-11_001.jsonl",
        "2026-11_001.jsonl\n", "2026-11-001.jsonl", "2026-11_001", "2026-11_001.json", "x2026-11_001.jsonl",
        "\uff12\uff10\uff12\uff16-11_001.jsonl", "2026-11_\u0660\u0660\u0661.jsonl", "state.json", "",
    ]  # fmt: skip
    fixture.case("parse_part_name", "parse_part_name", rows=[
        {"input": n, "expected": None if (r := parse_part_name(n)) is None else list(r)} for n in names])  # fmt: skip
    fixture.case("part_names", "part_file_name_and_key", rows=[
        {"input": {"month": m, "part": p}, "expected": {"file_name": part_file_name(m, p), "key": part_key(m, p)}}
        for m, p in (("2026-11", 1), ("2026-11", 12), ("2026-11", 999), ("2026-01", 100))])  # fmt: skip
    stamps = [
        "2026-11-30T23:59:59Z", "2026-12-01T00:00:00Z", "2026-12-01T00:30:00+03:00", "2026-11-30T22:30:00-03:00",
        "2026-12-31T23:59:59-00:30", "2027-01-01T00:00:00Z", "2024-02-29T12:00:00Z", "2026-03-01T00:00:00+14:00",
    ]  # fmt: skip
    fixture.case("month_key", "month_key", rows=[{"input": s, "expected": month_key(parse_dt(s))} for s in stamps])

    state = lambda chat_id: support.json_bytes({  # noqa: E731
        "v": 1, "chat_id": chat_id, "title": "t", "username": None, "phase": "live", "last_id": 0, "floor_id": 0,
        "floor_reason": None, "last_recheck_at": None, "newest_date": None,
        "backfill": {"done": False, "head_id": 0, "oldest_done_id": 0, "started_at": None}, "chunks": {},
        "updated_at": support.NOW_TEXT,
    })  # fmt: skip
    tree = {
        "alpha_-1001000000001/state.json": state(-1001000000001),
        "alpha_-1001000000001/2026-11_001.jsonl": b"",
        "zzz_-1001000000001/2026-11_001.jsonl": b"",
        "renamed_-1001000000002/state.json": state(-1001000000002),
        "mmm_-1001000000003/state.json": b"{",
        "aaa_-1001000000003/2026-11_001.jsonl": b"",
        "moved_-1001000000005/state.json": state(-1001000000004),
        "plain_-1001000000006/2026-11_001.jsonl": b"",
        "Upper_-1001000000007/state.json": state(-1001000000007),
        "_exports/chat.json": b"[]\n",
        "_packs/p1/pack.json": b"{}\n",
        "_trim_log.jsonl": b"",
        "notes.txt": b"not a folder\n",
    }
    root_rel = fixture.tree("trees/find/root", tree)
    with support.scratch() as tmp:
        root = support.load_tree(tmp / "root", tree)
        rows = [
            {"chat_id": cid, "expected": None if (f := find_chat_folder(root, cid)) is None else f.name}
            for cid in (-1001000000001, -1001000000002, -1001000000003, -1001000000004, -1001000000005,
                        -1001000000006, -1001000000007, -1001000000008, 42)
        ]  # fmt: skip
        listing = [f.name for f in iter_chat_folders(root)]
    fixture.case("find_chat_folder", "find_chat_folder", input={"root": root_rel}, rows=rows)
    fixture.case("iter_chat_folders", "iter_chat_folders", input={"root": root_rel}, expected={"names": listing})

    parts_tree = {
        name: b""
        for name in (
            "2026-11_002.jsonl", "2026-11_001.jsonl", "2026-10_001.jsonl", "2026-11_000.jsonl", "2026-13_001.jsonl",
            ".2026-11_001.jsonl.new", "state.json", "2026-11_001.jsonl.bak", "2027-01_010.jsonl", "2027-01_009.jsonl",
        )
    }  # fmt: skip
    parts_tree["2026-12_001.jsonl/inner.txt"] = b"a directory named like a part\n"
    parts_rel = fixture.tree("trees/parts/folder", parts_tree)
    with support.scratch() as tmp:
        folder = support.load_tree(tmp / "folder", parts_tree)
        part_names_found = [p.name for p in list_parts(folder)]
    fixture.case("list_parts", "list_parts", description="a directory named like a part is not a part",
                 input={"folder": parts_rel}, expected={"names": part_names_found})  # fmt: skip
    return fixture.finish()


def build_textnorm(out: Any, version: str) -> int:
    from chatimport.search_fold import search_key
    from chatimport.textnorm import fold, transliterate
    from chatimport.storage.layout import slugify

    fixture = support.FixtureSet(
        out,
        "textnorm",
        "Text keys. Table cases carry `rows`; `sweep` rows are [input, fold, transliterate, search_key, slugify].",
        version,
    )
    fixture.extra["unicode_version"] = unicodedata.unidata_version
    fixture.case("fold", "fold", rows=[{"input": s, "expected": fold(s)} for s in fold_inputs()])
    fixture.case("transliterate", "transliterate", rows=[
        {"input": s, "expected": transliterate(s)} for s in slug_inputs() + fold_inputs()])  # fmt: skip
    fixture.case("search_key", "search_key", rows=[{"input": s, "expected": search_key(s)} for s in search_inputs()])
    chars = sweep_chars()
    fixture.case(
        "sweep",
        "sweep",
        description="one character per row over stable Unicode blocks",
        columns=["input", "fold", "transliterate", "search_key", "slugify"],
        rows=[[c, fold(c), transliterate(c), search_key(c), slugify(c)] for c in chars],
    )
    return fixture.finish()


def build_refs(out: Any, version: str) -> int:
    from chatimport.refs import display_ref, parse_ref

    fixture = support.FixtureSet(
        out,
        "refs",
        "Reference parsing. Each row: input string -> kind, value, number, identity, username, "
        "display_ref and display_ref with digest. Rows tagged `exotic` rely on Python's Unicode digit handling.",
        version,
    )
    rows: list[dict[str, Any]] = []
    for text in REF_INPUTS:
        parsed = parse_ref(text)
        row: dict[str, Any] = {
            "input": text,
            "expected": {
                "kind": str(parsed.kind),
                "value": parsed.value,
                "number": parsed.number,
                "identity": parsed.identity,
                "username": parsed.username,
                "display_ref": display_ref(text),
                "display_ref_digest": display_ref(text, digest=True),
            },
        }
        if any(ord(c) > 0x7F and unicodedata.category(c) == "Nd" for c in text):
            row["exotic"] = True
        rows.append(row)
    fixture.case("parse_ref", "parse_ref", rows=rows)
    return fixture.finish()
