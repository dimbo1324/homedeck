"""The cleanup contract (`api/cleanup.rs`), mirrored field for field."""

import re
from pathlib import Path

import pytest
from common_helpers import NOW_TEXT

from homedeck_common import api
from homedeck_common.ctl import COLLECTOR_REPLY_ADAPTER, Commands, ReplySwitched, ReplyWiped

RUST_API = Path(__file__).resolve().parents[3] / "crates" / "server-common" / "src" / "api"


def rust_source() -> str:
    return (RUST_API / "cleanup.rs").read_text(encoding="utf-8")


def test_the_targets_are_the_rust_ones_in_the_rust_order() -> None:
    declared = re.search(r"pub enum CleanupTarget \{(.*?)\}", rust_source(), re.S)
    assert declared is not None
    names = [line.strip().rstrip(",").lower() for line in declared.group(1).split("\n")]
    names = [name for name in names if name]
    assert names == [target.value for target in api.CleanupTarget]


def test_the_consequence_codes_are_the_rust_ones() -> None:
    block = rust_source().split("pub mod consequence")[1]
    rust = set(re.findall(r'pub const \w+: &str = "([a-z_]+)";', block))
    python = {
        value
        for name, value in vars(api.Consequence).items()
        if name.isupper() and isinstance(value, str)
    }
    assert python == rust


def test_the_phrase_is_the_rust_one() -> None:
    assert f'"{api.CLEANUP_PHRASE}"' in rust_source()


@pytest.mark.parametrize(
    "typed",
    ["УДАЛИТЬ ВСЁ", "удалить всё", "  Удалить   Всё ", "УДАЛИТЬ ВСЕ", "удалить все"],
)
def test_the_phrase_is_accepted_in_any_case_and_spacing(typed: str) -> None:
    assert api.phrase_matches(typed)


@pytest.mark.parametrize(
    "typed", ["", "УДАЛИТЬ", "ВСЁ", "удалить всё!", "yes", "УДАЛИТЬВСЁ", "ДА"]
)
def test_a_wrong_phrase_is_refused(typed: str) -> None:
    assert not api.phrase_matches(typed)


def test_a_plan_reads_what_the_server_sends() -> None:
    plan = api.CleanupPlan.model_validate(
        {
            "token": "t",
            "expires_at": NOW_TEXT,
            "remove": [],
            "keep": [],
            "consequences": ["no_backup_left"],
            "needs_phrase": True,
            "phrase": api.CLEANUP_PHRASE,
        }
    )
    assert plan.needs_phrase
    assert plan.phrase == api.CLEANUP_PHRASE


def test_a_request_is_sent_with_the_wire_names() -> None:
    request = api.CleanupPrepareRequest(targets=[api.CleanupTarget.ARCHIVE])
    assert request.to_json_dict() == {"targets": ["archive"]}
    run = api.CleanupRunRequest(token="t")
    assert run.to_json_dict() == {"token": "t", "phrase": None}


def test_an_unknown_target_does_not_parse() -> None:
    with pytest.raises(ValueError, match="target"):
        api.CleanupTargetView.model_validate(
            {"target": "everything", "bytes": 0, "items": 0, "effect": "x"}
        )


def test_the_collector_wipe_command_and_reply_are_mirrored() -> None:
    assert Commands.WIPE_ARCHIVE == "wipe_archive"
    reply = COLLECTOR_REPLY_ADAPTER.validate_python(
        {"outcome": "wiped", "chats": 2, "files": 5, "bytes": 99}
    )
    assert isinstance(reply, ReplyWiped)
    assert (reply.chats, reply.files, reply.bytes) == (2, 5, 99)
    assert reply.offline_parts == []


def test_the_wipe_reply_names_the_parts_left_alone() -> None:
    reply = COLLECTOR_REPLY_ADAPTER.validate_python(
        {"outcome": "wiped", "chats": 0, "files": 0, "bytes": 0, "offline_parts": [2, 3]}
    )
    assert isinstance(reply, ReplyWiped)
    assert reply.offline_parts == [2, 3]


def test_the_storage_switch_command_and_reply_are_mirrored() -> None:
    assert Commands.STORAGE_SWITCH == "storage_switch"
    reply = COLLECTOR_REPLY_ADAPTER.validate_python(
        {
            "outcome": "switched",
            "number": 2,
            "chats": 4,
            "files": 9,
            "bytes": 1024,
            "skipped_folders": 0,
        }
    )
    assert isinstance(reply, ReplySwitched)
    assert (reply.number, reply.chats, reply.files) == (2, 4, 9)
