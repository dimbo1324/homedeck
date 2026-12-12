"""Records what ChatImport's own code does, as golden fixtures for `homedeck-chats`.

Why this exists: `crates/homedeck-chats` must read and write ChatImport's archive format byte
for byte (Q69, guide section 6). The fixtures are produced by *running* the Python
implementation on invented inputs, so the Rust tests compare against files and no test needs
Python or a live archive. Nothing here re-implements the behaviour it records: every expected
byte comes from a ChatImport function (`record_to_bytes`, `save_state`, `slugify`,
`ChunkWriter`, `Trimmer`, `recover_chat`, ...). The only hand-made files are the *inputs*,
including damaged folders that stand in for a crash.

Run (Python 3.14, standard library only; ChatImport's modules used here import nothing else)::

    python tests/golden/chatimport/generate_reference.py
    python tests/golden/chatimport/generate_reference.py --source PATH/TO/chatradar-main
    python tests/golden/chatimport/generate_reference.py --out SOME/OTHER/DIR

Without `--source` the sources of commit `e2463be` are taken from git history (`git archive`)
into a temporary directory outside the repository, because the `NEW/` folder is deleted from
the tree when the Telegram work ends.

Output goes to `tests/golden/chatimport/fixtures/`: one directory per set, each with an
`index.json` that describes its own schema. It sits here, not under
`crates/homedeck-chats/tests/fixtures/chatimport/`, because `crates/*` is the workspace member
glob and a crate directory without a `Cargo.toml` breaks every cargo command; stage T1 moves
the directory with `git mv` and changes `DEFAULT_OUT`. The sets are deleted and rewritten on
every run, and a second run produces byte-identical files: time is frozen
(`2026-12-01T04:00:13Z`), no locale or time zone is consulted, every folder is listed sorted,
and ChatImport's own defaults (its data folder, its clock) are never used - explicit temporary
paths and a fixed clock are passed everywhere. Nothing touches the network.

Deliberately not recorded, because the answer depends on the machine: dates without a zone
(Python reads them as local time), a `state.json` that exists but cannot be read (a sharing
violation or a permission error), file locks, and the Windows Mark-of-the-Web stream.

Text in Cyrillic or Spanish appears only as `\\u` escapes in this code and as real characters in
the generated files (Q69, D10).
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import gen_support as support  # noqa: E402

DEFAULT_OUT = HERE / "fixtures"


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate the ChatImport golden fixtures.")
    parser.add_argument("--source", type=Path, help="a chatradar-main folder (default: git history)")
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT, help="fixture directory to rewrite")
    args = parser.parse_args()
    out: Path = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    with support.source_folder(args.source) as source:
        version = support.attach_source(source)
        import gen_text
        import gen_records
        import gen_recover
        import gen_state
        import gen_trim
        import gen_writer

        builders = (
            ("records", gen_records.build),
            ("state", gen_state.build),
            ("layout", gen_text.build_layout),
            ("textnorm", gen_text.build_textnorm),
            ("refs", gen_text.build_refs),
            ("writer", gen_writer.build),
            ("trim", gen_trim.build),
            ("recover", gen_recover.build),
        )
        for name, build in builders:
            print(f"{name}: {build(out, version)} cases")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
