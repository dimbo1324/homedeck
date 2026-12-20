import re
from datetime import timedelta

from homedeck_common import cache_keys, subjects
from homedeck_common.subjects import Consumers


def string_constants() -> dict[str, str]:
    return {
        name: value
        for name, value in vars(subjects).items()
        if name.isupper() and isinstance(value, str)
    }


def matches(pattern: str, subject: str) -> bool:
    pattern_tokens, tokens = pattern.split("."), subject.split(".")
    for index, token in enumerate(pattern_tokens):
        if token == ">":
            return len(tokens) > index
        if index >= len(tokens) or (token != "*" and token != tokens[index]):
            return False
    return len(tokens) == len(pattern_tokens)


class TestUniqueness:
    def test_stream_names_and_subject_patterns_are_unique(self) -> None:
        names = [spec.name for spec in subjects.ALL_STREAMS]
        patterns = [pattern for spec in subjects.ALL_STREAMS for pattern in spec.subjects]
        assert len(names) == len(set(names)) == 7
        assert len(patterns) == len(set(patterns))

    def test_subject_constants_are_unique(self) -> None:
        constants = {
            name: value
            for name, value in string_constants().items()
            if re.match(r"^(MEDIA|LINK|ENRICH|DIGEST|JOB)_", name)
        }
        assert len(set(constants.values())) == len(constants)

    def test_consumer_names_are_unique(self) -> None:
        names = [v for k, v in vars(Consumers).items() if k.isupper()]
        assert len(names) == len(set(names)) == 14

    def test_every_stream_subject_belongs_to_exactly_one_stream(self) -> None:
        concrete = [
            value
            for name, value in string_constants().items()
            if re.match(r"^(MEDIA|LINK|ENRICH|DIGEST|JOB)_", name)
        ]
        concrete += [
            subjects.msg_ingested(1),
            subjects.msg_edited(1),
            subjects.msg_deleted(1),
            subjects.alert("info"),
            subjects.enrich_done("ocr"),
        ]
        for subject in concrete:
            owners = [
                spec.name
                for spec in subjects.ALL_STREAMS
                if any(matches(pattern, subject) for pattern in spec.subjects)
            ]
            assert len(owners) == 1, subject

    def test_core_subjects_belong_to_no_stream(self) -> None:
        for subject in (
            subjects.COLLECTOR_STATUS,
            subjects.heartbeat("bot"),
            subjects.ctl_collector("pause"),
            subjects.RPC_EMBED,
        ):
            assert not any(
                matches(pattern, subject)
                for spec in subjects.ALL_STREAMS
                for pattern in spec.subjects
            ), subject


class TestNames:
    def test_functions_format_like_rust(self) -> None:
        assert subjects.msg_ingested(-1001) == "msg.ingested.-1001"
        assert subjects.msg_edited(5) == "msg.edited.5"
        assert subjects.msg_deleted(5) == "msg.deleted.5"
        assert subjects.enrich_done("ocr") == subjects.ENRICH_OCR
        assert subjects.alert("critical") == "evt.alert.critical"
        assert subjects.ctl_collector("trim") == "ctl.collector.trim"
        assert subjects.heartbeat("linker") == "evt.heartbeat.linker"
        assert subjects.HEARTBEAT_ALL == "evt.heartbeat.*"

    def test_wildcards(self) -> None:
        assert matches(subjects.MSG_INGESTED_ALL, subjects.msg_ingested(1))
        assert matches(subjects.HEARTBEAT_ALL, subjects.heartbeat("x"))

    def test_the_fixed_values(self) -> None:
        assert subjects.DIGEST_DRAFT == "digest.draft"
        assert subjects.JOB_DIGEST_BUILD == "job.digest.build"
        assert subjects.LINK_FOUND == "link.found"
        assert subjects.LOCKS_BUCKET == "locks"
        assert subjects.GPU_LOCK_KEY == "gpu"
        assert Consumers.BOT_DIGEST == "bot-digest"
        assert Consumers.BOT_ALERT == "bot-alert"


class TestPolicy:
    def test_retention_matches_the_spec(self) -> None:
        days = {spec.name: subjects.retention_days(spec) for spec in subjects.ALL_STREAMS}
        assert days == {
            "MSG": 14,
            "MEDIA": 30,
            "LINK": 30,
            "ENRICH": 7,
            "DIGEST": 90,
            "ALERT": 7,
            "JOBS": 7,
        }

    def test_delivery_policy(self) -> None:
        assert subjects.MAX_DELIVER == 5
        assert subjects.BACKOFF == (10.0, 60.0, 300.0, 1800.0)
        assert len(subjects.BACKOFF) == subjects.MAX_DELIVER - 1
        assert list(subjects.BACKOFF) == sorted(subjects.BACKOFF)
        assert timedelta(minutes=5).total_seconds() == subjects.ACK_WAIT
        assert timedelta(minutes=10).total_seconds() == subjects.LOCK_TTL
        assert subjects.DUPLICATE_WINDOW == 120.0


class TestCacheKeys:
    def test_keys_and_ttls(self) -> None:
        assert cache_keys.embedding("bge-m3", "abc") == "emb:bge-m3:abc"
        assert cache_keys.search("h") == "search:h"
        assert cache_keys.confirmation("tok") == "confirm:tok"
        assert cache_keys.CONFIRMATION_TTL == 60
        assert cache_keys.EMBEDDING_TTL == 90 * 24 * 3600
        assert cache_keys.COLLECTOR_STATUS == "collector:status"
        assert cache_keys.COLLECTOR_STATUS_TTL == 3600
