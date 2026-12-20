import json
from datetime import UTC, datetime
from pathlib import Path
from typing import Any, ClassVar, cast

import pytest
from common_helpers import LINK_RESULT, MEDIA_REF, NOW, NOW_TEXT, SHA, envelope_bytes
from hypothesis import given
from hypothesis import strategies as st
from pydantic import ValidationError
from ulid import ULID

from homedeck_common import events, subjects
from homedeck_common.events import (
    ENRICH_DONE_ADAPTER,
    Alert,
    AlertLevel,
    DigestBuildJob,
    DigestEvent,
    DigestRewriteJob,
    DigestStatus,
    EmbedKind,
    EmbedReply,
    EmbedRequest,
    Envelope,
    FailedDone,
    Heartbeat,
    LinkDone,
    LinkFound,
    LinkResult,
    MediaJob,
    MediaRef,
    MediaType,
    MsgDeleted,
    MsgEdited,
    MsgIngested,
    OcrDone,
    PeriodJob,
    ReindexJob,
    TranscriptDone,
    blob_event_id,
    clip_text,
    decode_envelope,
    enrich_subject,
    message_event_id,
    new_event_id,
)

jsonschema = pytest.importorskip("jsonschema")

CONTRACTS = Path(__file__).resolve().parents[3] / "contracts" / "events"
PAYLOADS: dict[str, Any] = json.loads((CONTRACTS / "payloads.schema.json").read_text("utf-8"))
ENVELOPE: dict[str, Any] = json.loads((CONTRACTS / "envelope.schema.json").read_text("utf-8"))


def schema_for(name: str) -> dict[str, Any]:
    return PAYLOADS["$defs"][name]


def validator(name: str) -> Any:
    return jsonschema.Draft202012Validator({"$ref": f"#/$defs/{name}", "$defs": PAYLOADS["$defs"]})


def check_against_schema(name: str, model: Any, branch: dict[str, Any] | None = None) -> None:
    """The dump validates, uses only names the schema knows and carries every required one."""
    dumped = model.to_json_dict()
    validator(name).validate(dumped)
    definition = branch or schema_for(name)
    assert set(dumped) <= set(definition["properties"]), set(dumped) - set(definition["properties"])
    assert set(definition["required"]) <= set(dumped)
    model_type = cast("Any", type(model))
    assert model_type.model_validate(dumped) == model
    assert model_type.model_validate_json(model.to_json_bytes()) == model


SAMPLES: list[tuple[str, Any]] = [
    (
        "msg.ingested",
        MsgIngested(
            chat_id=-1001,
            msg_id=5,
            date=NOW,
            text="hola",
            text_truncated=False,
            lang="es",
            text_hash=-123,
            sender_id=9,
            reply_to=4,
            topic_id=2,
            grouped_id=77,
            forwarded=True,
            service=None,
            media_type=MediaType.PHOTO,
            url_count=2,
        ),
    ),
    ("msg.ingested", MsgIngested(chat_id=1, msg_id=2, date=NOW)),
    (
        "msg.edited",
        MsgEdited(chat_id=1, msg_id=2, date=NOW, edit_date=NOW, text="x", lang="en", text_hash=3),
    ),
    ("msg.deleted", MsgDeleted(chat_id=1, msg_ids=[1, 2, 3], deleted_at=NOW)),
    (
        "media.job",
        MediaJob(
            chat_id=1,
            msg_id=2,
            date=NOW,
            media_type=MediaType.VOICE,
            file_path="2026-12/2.ogg",
            sha256=SHA,
            mime="audio/ogg",
            size=1000,
            duration_s=12.5,
            grouped_id=None,
            lang_hint="ru",
            candidate=True,
        ),
    ),
    (
        "link.found",
        LinkFound(url="https://example.com", url_hash=SHA, chat_id=1, msg_id=2, date=NOW),
    ),
    (
        "digest.event",
        DigestEvent(
            digest_id=3,
            status=DigestStatus.APPROVED,
            target="@c",
            period_from=NOW,
            period_to=NOW,
            publish_at=NOW,
        ),
    ),
    (
        "alert",
        Alert(
            level=AlertLevel.WARNING,
            code="job_failed",
            service="bot",
            message="m",
            details={"attempts": 5},
        ),
    ),
    (
        "job.digest.build",
        DigestBuildJob(
            period_from=NOW,
            period_to=NOW,
            target="@c",
            chat_tags=["banks"],
            chat_ids=[1],
            style=None,
            requested_by="tg:1",
            schedule="weekly",
        ),
    ),
    (
        "job.digest.rewrite",
        DigestRewriteJob(digest_id=1, item_no=2, instructions="shorter", requested_by="tg:1"),
    ),
    ("job.reindex", ReindexJob.model_validate({"chat_id": 5, "from": NOW, "requested_by": "cli"})),
    ("job.period", PeriodJob.model_validate({"from": NOW, "to": NOW, "requested_by": "scheduler"})),
    ("heartbeat", Heartbeat(service="bot", at=NOW, version="0.1.0")),
    ("rpc.embed.request", EmbedRequest(texts=["a", "b"], kind=EmbedKind.PASSAGE)),
    (
        "rpc.embed.reply",
        EmbedReply(model="bge-m3", dim=2, vectors=[[0.5, 0.25], [1.0, 0.0]], error=None),
    ),
]


class TestPayloadContracts:
    @pytest.mark.parametrize(
        ("name", "model"), SAMPLES, ids=[f"{n}-{i}" for i, (n, _) in enumerate(SAMPLES)]
    )
    def test_the_dump_is_what_the_schema_describes(self, name: str, model: Any) -> None:
        check_against_schema(name, model)

    def test_media_ref_and_link_result(self) -> None:
        check_against_schema("mediaRef", MediaRef.model_validate(MEDIA_REF))
        check_against_schema("linkResult", LinkResult.model_validate(LINK_RESULT))

    ENRICH: ClassVar[list[Any]] = [
        TranscriptDone(
            media=MediaRef.model_validate(MEDIA_REF), model="whisper", lang="es", chars=10
        ),
        OcrDone(media=MediaRef.model_validate(MEDIA_REF), model="tesseract", chars=3),
        events.VisionDone(media=MediaRef.model_validate(MEDIA_REF), model="qwen", chars=3),
        events.DocumentDone(
            media=MediaRef.model_validate(MEDIA_REF), model="pypdf", pages=2, chars=9
        ),
        LinkDone(
            link=LinkResult.model_validate(LINK_RESULT),
            internal=events.InternalLink(chat_id=1, msg_id=2),
        ),
        LinkDone(link=LinkResult.model_validate(LINK_RESULT), internal=None),
        events.EmbeddingDone(
            chat_id=1, msg_id=2, target=events.EmbeddingTarget.LINK, model="bge-m3"
        ),
        events.RelevanceDone(
            chat_id=1, msg_id=2, date=NOW, topic="banks", score=0.75, decided_by="embed"
        ),
        FailedDone(stage="ocr", media=MediaRef.model_validate(MEDIA_REF), url_hash=None, error="e"),
        FailedDone(stage="link", media=None, url_hash=SHA, error="e"),
    ]

    @pytest.mark.parametrize("done", ENRICH, ids=[d.kind for d in ENRICH])
    def test_every_enrich_variant_matches_its_schema_branch(self, done: Any) -> None:
        branch = next(
            b
            for b in schema_for("enrich.done")["oneOf"]
            if b["properties"]["kind"]["const"] == done.kind
        )
        check_against_schema("enrich.done", done, branch)

    @pytest.mark.parametrize("done", ENRICH, ids=[d.kind for d in ENRICH])
    def test_the_discriminator_picks_the_variant_from_json(self, done: Any) -> None:
        parsed = ENRICH_DONE_ADAPTER.validate_python(done.to_json_dict())
        assert type(parsed) is type(done)
        assert parsed == done

    def test_an_unknown_kind_is_rejected(self) -> None:
        with pytest.raises(ValidationError):
            ENRICH_DONE_ADAPTER.validate_python({"kind": "telepathy", "chars": 1})

    def test_a_variant_missing_its_fields_is_rejected(self) -> None:
        with pytest.raises(ValidationError):
            ENRICH_DONE_ADAPTER.validate_python({"kind": "ocr"})

    @pytest.mark.parametrize("done", ENRICH, ids=[d.kind for d in ENRICH])
    def test_the_subject_follows_the_kind(self, done: Any) -> None:
        assert enrich_subject(done) == subjects.enrich_done(done.kind)

    def test_enrich_subject_refuses_other_models(self) -> None:
        with pytest.raises(ValueError, match="EnrichDone"):
            enrich_subject(Heartbeat(service="a", at=NOW, version="v"))


class TestModelRules:
    def test_unknown_fields_are_ignored_like_serde(self) -> None:
        parsed = MsgDeleted.model_validate(
            {"chat_id": 1, "msg_ids": [], "deleted_at": NOW_TEXT, "future": True}
        )
        assert parsed.msg_ids == []

    def test_optional_fields_default_to_none_and_flags_to_false(self) -> None:
        parsed = MsgIngested.model_validate({"chat_id": 1, "msg_id": 2, "date": NOW_TEXT})
        assert parsed.text is None
        assert parsed.media_type is None
        assert parsed.forwarded is False
        assert parsed.url_count == 0
        assert parsed.text_truncated is False

    def test_a_timestamp_needs_a_zone(self) -> None:
        with pytest.raises(ValidationError):
            MsgDeleted.model_validate(
                {"chat_id": 1, "msg_ids": [], "deleted_at": "2026-12-20T15:04:05"}
            )

    def test_offsets_are_accepted_and_serialised_as_instants(self) -> None:
        parsed = MsgDeleted.model_validate(
            {"chat_id": 1, "msg_ids": [], "deleted_at": "2026-12-20T18:04:05+03:00"}
        )
        assert parsed.deleted_at == NOW

    def test_unsigned_fields_reject_negatives(self) -> None:
        with pytest.raises(ValidationError):
            MsgIngested.model_validate(
                {"chat_id": 1, "msg_id": 2, "date": NOW_TEXT, "url_count": -1}
            )

    def test_from_is_the_wire_name_and_from_underscore_the_python_one(self) -> None:
        assert (
            ReindexJob.model_validate({"from": NOW, "requested_by": "x"}).to_json_dict()["from"]
            == NOW_TEXT
        )
        assert ReindexJob.model_validate({"from": NOW_TEXT, "requested_by": "x"}).from_ == NOW
        assert PeriodJob().to_json_dict() == {"from": None, "to": None, "requested_by": ""}

    def test_embed_kind_defaults_to_query(self) -> None:
        assert EmbedRequest(texts=[]).kind is EmbedKind.QUERY
        assert EmbedRequest.model_validate({"texts": ["a"]}).to_json_dict()["kind"] == "query"

    def test_media_type_parse_and_subjects(self) -> None:
        assert MediaType.parse("voice") is MediaType.VOICE
        assert MediaType.parse("hologram") is MediaType.OTHER
        assert MediaType.VOICE.job_subject() == subjects.MEDIA_VOICE
        assert MediaType.VIDEO_NOTE.job_subject() == subjects.MEDIA_VIDEO_NOTE
        assert MediaType.DOCUMENT.job_subject() == subjects.MEDIA_DOCUMENT
        for ignored in (MediaType.VIDEO, MediaType.STICKER, MediaType.OTHER):
            assert ignored.job_subject() is None

    def test_enum_values_match_the_schema(self) -> None:
        assert sorted(m.value for m in MediaType) == sorted(schema_for("mediaType")["enum"])
        assert sorted(s.value for s in DigestStatus) == sorted(
            schema_for("digest.event")["properties"]["status"]["enum"]
        )
        assert sorted(a.value for a in AlertLevel) == sorted(
            schema_for("alert")["properties"]["level"]["enum"]
        )
        assert sorted(e.value for e in events.EmbeddingTarget) == ["link", "media", "text"]
        assert sorted(k.value for k in EmbedKind) == sorted(
            schema_for("rpc.embed.request")["properties"]["kind"]["enum"]
        )


class TestEnvelope:
    def test_the_wire_form_matches_the_envelope_schema(self) -> None:
        envelope = Envelope[Alert].new(
            "evt.alert.warning",
            "svc",
            Alert(level=AlertLevel.WARNING, code="c", service="s", message="m"),
        )
        wire = json.loads(envelope.encode())
        jsonschema.Draft202012Validator(ENVELOPE).validate(wire)
        assert set(wire) == {"v", "id", "type", "ts", "source", "payload"}
        assert wire["v"] == 1
        assert wire["type"] == "evt.alert.warning"
        assert wire["source"] == "svc"

    def test_with_id_keeps_the_given_id(self) -> None:
        envelope = Envelope[dict[str, int]].with_id(
            "msg.ingested:1:2:0", "msg.ingested", "indexer", {"a": 1}
        )
        assert envelope.id == "msg.ingested:1:2:0"
        assert envelope.kind == "msg.ingested"

    def test_decode_round_trip_with_a_model(self) -> None:
        original = Envelope[DigestEvent].new(
            "digest.draft",
            "ctl",
            DigestEvent(
                digest_id=1, status=DigestStatus.DRAFT, target="@c", period_from=NOW, period_to=NOW
            ),
        )
        decoded = decode_envelope(original.encode(), DigestEvent)
        assert decoded.payload == original.payload
        assert (decoded.id, decoded.kind, decoded.source, decoded.v) == (
            original.id,
            "digest.draft",
            "ctl",
            1,
        )

    def test_decode_with_a_union_adapter(self) -> None:
        data = envelope_bytes(
            OcrDone(media=MediaRef.model_validate(MEDIA_REF), model="t", chars=1).to_json_dict()
        )
        decoded = decode_envelope(data, ENRICH_DONE_ADAPTER)
        assert isinstance(decoded.payload, OcrDone)

    def test_a_bad_payload_is_a_validation_error_without_leaking_via_loc(self) -> None:
        with pytest.raises(ValidationError):
            decode_envelope(envelope_bytes({"digest_id": "x"}), DigestEvent)

    def test_a_missing_envelope_field_is_rejected(self) -> None:
        with pytest.raises(ValidationError):
            decode_envelope(b'{"v":1,"payload":{}}', DigestEvent)

    def test_garbage_is_rejected(self) -> None:
        with pytest.raises(ValidationError):
            decode_envelope(b"not json", DigestEvent)


class TestIds:
    def test_event_ids_are_ulids(self) -> None:
        first, second = new_event_id(), new_event_id()
        assert len(first) == 26
        assert first != second
        assert str(ULID.from_str(first)) == first

    def test_deterministic_ids_use_the_rust_format(self) -> None:
        assert (
            message_event_id("msg.edited", -1001, 5, 1700000000) == "msg.edited:-1001:5:1700000000"
        )
        assert blob_event_id("transcript", "abc") == "transcript:abc"


class TestClipText:
    def test_short_text_is_unchanged(self) -> None:
        assert clip_text("hola") == ("hola", False)
        assert clip_text("a" * 4096) == ("a" * 4096, False)

    def test_long_ascii_is_cut_at_the_limit(self) -> None:
        clipped, truncated = clip_text("a" * 5000)
        assert (clipped, truncated) == ("a" * 4096, True)

    def test_two_byte_characters_are_never_split(self) -> None:
        clipped, truncated = clip_text("я" * 3000)
        assert truncated
        assert clipped == "я" * 2048

    def test_four_byte_characters_are_never_split(self) -> None:
        clipped, truncated = clip_text("😀" * 2000)
        assert truncated
        assert clipped == "😀" * 1024

    def test_a_character_straddling_the_limit_is_dropped(self) -> None:
        clipped, _ = clip_text("a" + "я" * 3000)
        assert clipped == "a" + "я" * 2047
        assert len(clipped.encode()) == 4095

    @given(st.text(max_size=6000))
    def test_property_prefix_valid_and_flagged(self, text: str) -> None:
        clipped, truncated = clip_text(text)
        assert len(clipped.encode()) <= 4096
        assert text.startswith(clipped)
        assert truncated == (len(text.encode()) > 4096)
        if not truncated:
            assert clipped == text


def test_utc_now_is_aware() -> None:
    now = events.utc_now()
    assert now.tzinfo is not None
    assert now.utcoffset() == datetime.now(UTC).utcoffset()
