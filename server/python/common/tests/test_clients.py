import json
from collections.abc import Awaitable, Callable
from typing import Any

import httpx
import pytest
from common_helpers import (
    ACCEPTED,
    CHAT_VIEW,
    DIGEST_VIEW,
    JOB_VIEW,
    NOW_TEXT,
    SEARCH_HIT,
    STATUS_REPORT,
    Recorder,
)

from homedeck_common import api
from homedeck_common.clients import AgentClient, ControlApiClient, segment
from homedeck_common.errors import ApiError
from homedeck_common.events import DigestStatus
from homedeck_common.secrets import SecretStr
from homedeck_common.settings import DigestMode

BASE = "http://control:8080"

LOGIN_STATE = {"step": "code_sent", "problem": None}
RENDERING = {
    "parts_html": ["<b>a</b>"],
    "telegraph_title": "T",
    "telegraph_nodes": [{"tag": "p", "children": ["x"]}],
}
MODE = {"mode": "manual", "auto_publish_after_hours": 6}
QUEUE = {"stream": "MSG", "consumer": "c", "pending": 1, "ack_pending": 0, "redelivered": 0}
MEDIA_QUEUES = {
    "queues": [QUEUE],
    "by_status": [{"kind": "voice", "status": "done", "count": 3}],
    "links_by_status": [{"kind": "link", "status": "ok", "count": 2}],
    "recent_errors": [{"at": NOW_TEXT, "stage": "ocr", "key": "k", "error": "e"}],
}
USAGE = {
    "from": NOW_TEXT,
    "to": NOW_TEXT,
    "rows": [
        {
            "provider": "gemini",
            "model_group": "smart",
            "requests": 1,
            "prompt_tokens": 2,
            "completion_tokens": 3,
            "failures": 0,
        }
    ],
}
INTERESTS = {
    "threshold": 0.45,
    "topics": [
        {
            "name": "banks",
            "description": "d",
            "positive": ["p"],
            "negative": [],
            "learned_positive": 1,
            "learned_negative": 0,
        }
    ],
}
SETTINGS = {
    "timezone": "America/Montevideo",
    "digest_mode": "auto",
    "auto_publish_after_hours": 6,
    "default_target": "@c",
    "relevance_threshold": 0.45,
    "schedules": [JOB_VIEW],
}
BACKUP = {
    "id": "2026-12-20T03-00-00Z",
    "folder": "/data/backups/postgres/2026-12-20T03-00-00Z",
    "volumes": [{"number": 1, "file": "homedeck-db-x-001.zip", "bytes": 10, "sha256": "ab"}],
    "pieces": 3,
    "rows": 7,
    "bytes": 10,
    "took_s": 1.5,
    "kept": 14,
    "logs": {"outcome": "skipped", "reason": "no Docker proxy is configured"},
}
LOGS = {"service": "bot", "lines": ["a", "b"]}
CLEANUP_VIEW = {"target": "logs", "bytes": 10, "items": 2, "effect": "log_archives_removed"}
CLEANUP_OVERVIEW = {"targets": [CLEANUP_VIEW], "busy": False}
CLEANUP_PLAN = {
    "token": "tok",
    "expires_at": NOW_TEXT,
    "remove": [CLEANUP_VIEW],
    "keep": [],
    "consequences": ["old_logs_lost"],
    "needs_phrase": False,
    "phrase": None,
}
CLEANUP_RESULT = {
    "outcome": "partial",
    "steps": [
        {"target": "logs", "outcome": "ok", "items": 2, "bytes": 10, "reason": None},
        {
            "target": "archive",
            "outcome": "failed",
            "items": 0,
            "bytes": 0,
            "reason": "collector_unavailable",
        },
    ],
    "took_s": 0.5,
}

MORNING_REPORT = {
    "at": NOW_TEXT,
    "verdict": "look",
    "reasons": [{"code": "disk_low", "value": 7.5}],
}
WEEKLY_REPORT = {
    "at": NOW_TEXT,
    "week_from": NOW_TEXT,
    "week_to": NOW_TEXT,
    "history_days": 12,
    "enough_history": True,
}

Call = Callable[[ControlApiClient], Awaitable[Any]]
CASES: list[tuple[str, Call, str, str, Any, Any, type]] = [
    ("status", lambda c: c.status(), "GET", "/v1/status", None, STATUS_REPORT, api.StatusReport),
    ("list_chats", lambda c: c.list_chats(), "GET", "/v1/chats", None, [CHAT_VIEW], list),
    (
        "add_chat",
        lambda c: c.add_chat(api.AddChat(reference="@x", tags=["a"])),
        "POST",
        "/v1/chats",
        {"reference": "@x", "name": None, "tags": ["a"], "local_only": None, "lang_hint": None},
        CHAT_VIEW,
        api.ChatView,
    ),
    (
        "update_chat",
        lambda c: c.update_chat("-100/1", api.UpdateChat(local_only=False)),
        "PATCH",
        "/v1/chats/-100%2F1",
        {"local_only": False},
        CHAT_VIEW,
        api.ChatView,
    ),
    (
        "delete_chat",
        lambda c: c.delete_chat("5", True),
        "DELETE",
        "/v1/chats/5",
        {"confirm": True},
        ACCEPTED,
        api.Accepted,
    ),
    ("pause_all", lambda c: c.pause(), "POST", "/v1/collector/pause", None, ACCEPTED, api.Accepted),
    (
        "pause_one",
        lambda c: c.pause("5"),
        "POST",
        "/v1/chats/5/pause",
        None,
        ACCEPTED,
        api.Accepted,
    ),
    (
        "resume_all",
        lambda c: c.resume(),
        "POST",
        "/v1/collector/resume",
        None,
        ACCEPTED,
        api.Accepted,
    ),
    (
        "resume_one",
        lambda c: c.resume("5"),
        "POST",
        "/v1/chats/5/resume",
        None,
        ACCEPTED,
        api.Accepted,
    ),
    (
        "recheck",
        lambda c: c.recheck("5"),
        "POST",
        "/v1/chats/5/recheck",
        {"days": None},
        ACCEPTED,
        api.Accepted,
    ),
    (
        "trim",
        lambda c: c.trim(10, "5", True),
        "POST",
        "/v1/collector/trim",
        {"percent": 10, "chat": "5", "confirm": True},
        {"outcome": "trimmed"},
        dict,
    ),
    (
        "check",
        lambda c: c.check(True),
        "POST",
        "/v1/collector/check",
        {"repair": True},
        {"outcome": "checked"},
        dict,
    ),
    (
        "login_start",
        lambda c: c.login_start("+59899123456"),
        "POST",
        "/v1/telegram/login/start",
        {"phone": "+59899123456"},
        LOGIN_STATE,
        api.LoginState,
    ),
    (
        "login_code",
        lambda c: c.login_code("1 2 3 4 5"),
        "POST",
        "/v1/telegram/login/code",
        {"code": "1 2 3 4 5"},
        LOGIN_STATE,
        api.LoginState,
    ),
    (
        "logout",
        lambda c: c.logout(True),
        "POST",
        "/v1/telegram/logout",
        {"confirm": True},
        ACCEPTED,
        api.Accepted,
    ),
    (
        "list_digests",
        lambda c: c.list_digests(DigestStatus.DRAFT),
        "GET",
        "/v1/digests?status=draft",
        None,
        [DIGEST_VIEW],
        list,
    ),
    (
        "get_digest",
        lambda c: c.get_digest(12),
        "GET",
        "/v1/digests/12",
        None,
        DIGEST_VIEW,
        api.DigestView,
    ),
    (
        "rendering",
        lambda c: c.rendering(12),
        "GET",
        "/v1/digests/12/rendering",
        None,
        RENDERING,
        api.DigestRendering,
    ),
    (
        "build_digest",
        lambda c: c.build_digest(api.BuildDigest(period="week", target="@c")),
        "POST",
        "/v1/digests",
        {"period": "week", "target": "@c", "chat_tags": [], "chats": [], "style": None},
        ACCEPTED,
        api.Accepted,
    ),
    (
        "approve",
        lambda c: c.approve_digest(12),
        "POST",
        "/v1/digests/12/approve",
        None,
        DIGEST_VIEW,
        api.DigestView,
    ),
    (
        "publish",
        lambda c: c.publish_digest(12),
        "POST",
        "/v1/digests/12/publish",
        None,
        DIGEST_VIEW,
        api.DigestView,
    ),
    (
        "reject",
        lambda c: c.reject_digest(12),
        "POST",
        "/v1/digests/12/reject",
        None,
        DIGEST_VIEW,
        api.DigestView,
    ),
    (
        "rewrite",
        lambda c: c.rewrite_digest(12, api.RewriteDigest(instructions="shorter")),
        "POST",
        "/v1/digests/12/rewrite",
        {"item_no": None, "instructions": "shorter"},
        ACCEPTED,
        api.Accepted,
    ),
    (
        "remove_item",
        lambda c: c.remove_digest_item(12, 3),
        "POST",
        "/v1/digests/12/items/3/remove",
        None,
        DIGEST_VIEW,
        api.DigestView,
    ),
    (
        "edit",
        lambda c: c.edit_digest(12, api.EditDigest(content_md="# x")),
        "PUT",
        "/v1/digests/12/content",
        {"content_md": "# x"},
        DIGEST_VIEW,
        api.DigestView,
    ),
    (
        "feedback",
        lambda c: c.digest_feedback(12, api.DigestFeedback(item_no=1, verdict="up")),
        "POST",
        "/v1/digests/12/feedback",
        {"item_no": 1, "verdict": "up"},
        ACCEPTED,
        api.Accepted,
    ),
    (
        "published",
        lambda c: c.mark_published(
            12, api.DigestPublished(message_ids=[1, 2], telegraph_url="https://telegra.ph/x")
        ),
        "POST",
        "/v1/digests/12/published",
        {"message_ids": [1, 2], "telegraph_url": "https://telegra.ph/x"},
        DIGEST_VIEW,
        api.DigestView,
    ),
    (
        "digest_mode",
        lambda c: c.digest_mode(),
        "GET",
        "/v1/digests/mode",
        None,
        MODE,
        api.DigestModeView,
    ),
    (
        "set_digest_mode",
        lambda c: c.set_digest_mode(DigestMode.AUTO, 6, confirm=True),
        "PUT",
        "/v1/digests/mode",
        {"mode": "auto", "auto_publish_after_hours": 6, "confirm": True},
        MODE,
        api.DigestModeView,
    ),
    ("jobs", lambda c: c.jobs(), "GET", "/v1/jobs", None, [JOB_VIEW], list),
    (
        "run_job",
        lambda c: c.run_job("digest weekly"),
        "POST",
        "/v1/jobs/digest%20weekly/run",
        None,
        ACCEPTED,
        api.Accepted,
    ),
    (
        "reindex",
        lambda c: c.reindex(api.ReindexRequest.model_validate({"chat": "5", "from": "2026-01-01"})),
        "POST",
        "/v1/reindex",
        {"chat": "5", "from": "2026-01-01"},
        ACCEPTED,
        api.Accepted,
    ),
    ("backup", lambda c: c.backup_now(), "POST", "/v1/backup", None, BACKUP, api.BackupResult),
    (
        "cleanup_overview",
        lambda c: c.cleanup_overview(),
        "GET",
        "/v1/cleanup",
        None,
        CLEANUP_OVERVIEW,
        api.CleanupOverview,
    ),
    (
        "cleanup_prepare",
        lambda c: c.cleanup_prepare([api.CleanupTarget.DATABASE, api.CleanupTarget.LOGS]),
        "POST",
        "/v1/cleanup/prepare",
        {"targets": ["database", "logs"]},
        CLEANUP_PLAN,
        api.CleanupPlan,
    ),
    (
        "cleanup_run",
        lambda c: c.cleanup_run("tok", "УДАЛИТЬ ВСЁ"),
        "POST",
        "/v1/cleanup/run",
        {"token": "tok", "phrase": "УДАЛИТЬ ВСЁ"},
        CLEANUP_RESULT,
        api.CleanupResult,
    ),
    (
        "media_queues",
        lambda c: c.media_queues(),
        "GET",
        "/v1/media/queues",
        None,
        MEDIA_QUEUES,
        api.MediaQueues,
    ),
    (
        "usage",
        lambda c: c.usage("week"),
        "GET",
        "/v1/usage?period=week",
        None,
        USAGE,
        api.UsageReport,
    ),
    (
        "morning_report",
        lambda c: c.morning_report(),
        "GET",
        "/v1/reports/morning",
        None,
        MORNING_REPORT,
        api.MorningReport,
    ),
    (
        "morning_report_fresh",
        lambda c: c.morning_report(fresh=True),
        "GET",
        "/v1/reports/morning?fresh=true",
        None,
        MORNING_REPORT,
        api.MorningReport,
    ),
    (
        "weekly_report",
        lambda c: c.weekly_report(),
        "GET",
        "/v1/reports/weekly",
        None,
        WEEKLY_REPORT,
        api.WeeklyReport,
    ),
    (
        "weekly_report_fresh",
        lambda c: c.weekly_report(True),
        "GET",
        "/v1/reports/weekly?fresh=true",
        None,
        WEEKLY_REPORT,
        api.WeeklyReport,
    ),
    (
        "interests",
        lambda c: c.interests(),
        "GET",
        "/v1/interests",
        None,
        INTERESTS,
        api.InterestsView,
    ),
    (
        "add_example",
        lambda c: c.add_interest_example(
            api.AddInterestExample(topic="banks", text="t", polarity="positive")
        ),
        "POST",
        "/v1/interests/examples",
        {"topic": "banks", "text": "t", "polarity": "positive"},
        ACCEPTED,
        api.Accepted,
    ),
    ("logs", lambda c: c.logs("bot", 30), "GET", "/v1/logs/bot?n=30", None, LOGS, api.LogLines),
    (
        "restart",
        lambda c: c.restart_service("bot", True),
        "POST",
        "/v1/services/bot/restart",
        {"confirm": True},
        ACCEPTED,
        api.Accepted,
    ),
    ("settings", lambda c: c.settings(), "GET", "/v1/settings", None, SETTINGS, api.SettingsView),
    (
        "patch_settings",
        lambda c: c.patch_settings(api.SettingsPatch(relevance_threshold=0.5)),
        "PATCH",
        "/v1/settings",
        {
            "digest_mode": None,
            "auto_publish_after_hours": None,
            "default_target": None,
            "relevance_threshold": 0.5,
            "confirm": False,
        },
        SETTINGS,
        api.SettingsView,
    ),
    (
        "patch_settings_confirm",
        lambda c: c.patch_settings(api.SettingsPatch(digest_mode=DigestMode.AUTO, confirm=True)),
        "PATCH",
        "/v1/settings",
        {
            "digest_mode": "auto",
            "auto_publish_after_hours": None,
            "default_target": None,
            "relevance_threshold": None,
            "confirm": True,
        },
        SETTINGS,
        api.SettingsView,
    ),
]


@pytest.fixture
async def control():
    client = ControlApiClient.create(BASE, SecretStr("tok"), actor="tg:1", channel="bot")
    yield client
    await client.aclose()


@pytest.fixture
async def agent():
    client = AgentClient.create("http://agent:8080", SecretStr("tok"), actor="tg:1", channel="bot")
    yield client
    await client.aclose()


class TestControlApi:
    @pytest.mark.parametrize(
        ("call", "verb", "path", "body", "reply", "kind"),
        [c[1:] for c in CASES],
        ids=[c[0] for c in CASES],
    )
    async def test_every_endpoint(
        self,
        control: ControlApiClient,
        http: Recorder,
        call: Call,
        verb: str,
        path: str,
        body: Any,
        reply: Any,
        kind: type,
    ) -> None:
        http.add(json=reply)
        result = await call(control)
        request = http.last
        assert request.method == verb
        assert request.url.raw_path.decode() == path
        assert (json.loads(request.content) if request.content else None) == body
        assert isinstance(result, kind)
        if kind is list:
            assert len(result) == 1

    async def test_every_request_carries_the_three_headers(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(json=STATUS_REPORT)
        await control.status()
        headers = http.last.headers
        assert headers["authorization"] == "Bearer tok"
        assert headers["x-actor"] == "tg:1"
        assert headers["x-channel"] == "bot"

    async def test_for_actor_changes_only_the_actor_and_shares_the_pool(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(json=STATUS_REPORT)
        other = control.for_actor("tg:2")
        await other.status()
        assert http.last.headers["x-actor"] == "tg:2"
        assert http.last.headers["authorization"] == "Bearer tok"
        assert other.actor == "tg:2"
        assert control.actor == "tg:1"
        await control.status()
        assert http.last.headers["x-actor"] == "tg:1"

    async def test_the_audit_call_accepts_an_empty_reply(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(204)
        record = api.AuditRecord(action="stranger", params={"user_id": 5}, result="ignored")
        assert await control.audit(record) is None
        assert json.loads(http.last.content) == {
            "action": "stranger",
            "params": {"user_id": 5},
            "result": "ignored",
        }
        assert http.last.url.path == "/v1/audit"

    async def test_services_is_a_view_of_status(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(json=STATUS_REPORT)
        services = await control.services()
        assert services[0].service == "bot"
        assert services[0].state == "up"

    async def test_the_second_password_has_no_client_method(
        self, control: ControlApiClient
    ) -> None:
        assert not hasattr(control, "login_password")


class TestReports:
    async def test_the_morning_report_keeps_its_figures(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(json=MORNING_REPORT)
        report = await control.morning_report()
        assert report.verdict == api.Verdict.LOOK
        assert report.reasons[0].code == "disk_low"
        assert report.reasons[0].value == 7.5
        assert report.reasons[0].subject is None
        assert report.models_known is True
        assert report.spending is None

    async def test_a_report_that_is_not_a_report_is_an_api_error(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(json={"at": NOW_TEXT})
        with pytest.raises(ApiError, match="WeeklyReport"):
            await control.weekly_report()

    async def test_a_report_may_take_minutes_to_build(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(json=WEEKLY_REPORT)
        await control.weekly_report(fresh=True)
        assert http.last.extensions["timeout"]["read"] == 300.0


class TestErrors:
    async def test_an_error_body_becomes_a_typed_exception(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(404, json={"code": "not_found", "message": "no such chat"})
        with pytest.raises(ApiError) as raised:
            await control.get_digest(1)
        assert (raised.value.status, raised.value.code, raised.value.message) == (
            404,
            "not_found",
            "no such chat",
        )

    @pytest.mark.parametrize(
        "code",
        [
            "unauthorized",
            "forbidden",
            "bad_request",
            "conflict",
            "confirmation_required",
            "collector_unavailable",
            "upstream",
            "internal",
        ],
    )
    async def test_every_documented_code_passes_through(
        self, control: ControlApiClient, http: Recorder, code: str
    ) -> None:
        http.add(409, json={"code": code, "message": "m"})
        with pytest.raises(ApiError) as raised:
            await control.status()
        assert raised.value.code == code

    async def test_a_body_that_is_not_an_error_envelope_is_a_protocol_error(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(502, content=b"<html>bad gateway</html>")
        with pytest.raises(ApiError) as raised:
            await control.status()
        assert (raised.value.status, raised.value.code) == (502, "protocol")
        assert "html" not in raised.value.message

    async def test_a_timeout(self, control: ControlApiClient, http: Recorder) -> None:
        http.fail(httpx.ReadTimeout("slow"))
        with pytest.raises(ApiError) as raised:
            await control.status()
        assert (raised.value.status, raised.value.code) == (0, "timeout")

    async def test_an_unreachable_server(self, control: ControlApiClient, http: Recorder) -> None:
        http.fail(httpx.ConnectError("refused"))
        with pytest.raises(ApiError) as raised:
            await control.status()
        assert raised.value.code == "unavailable"
        assert "ConnectError" in raised.value.message

    async def test_a_success_that_is_not_json(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(200, content=b"nope")
        with pytest.raises(ApiError) as raised:
            await control.status()
        assert raised.value.code == "protocol"

    async def test_a_success_with_the_wrong_shape(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(json={"unexpected": True})
        with pytest.raises(ApiError, match="StatusReport"):
            await control.status()

    async def test_a_list_endpoint_that_returns_an_object(
        self, control: ControlApiClient, http: Recorder
    ) -> None:
        http.add(json={"a": 1})
        with pytest.raises(ApiError, match="list of ChatView"):
            await control.list_chats()

    def test_api_error_text(self) -> None:
        error = ApiError(404, "not_found", "x")
        assert str(error) == "not_found (404): x"


class TestAgent:
    async def test_ask(self, agent: AgentClient, http: Recorder) -> None:
        http.add(
            json={
                "conversation_id": "c1",
                "answer_id": 41,
                "answer_md": "text [1]",
                "citations": [
                    {
                        "n": 1,
                        "chat_id": 1,
                        "msg_id": 2,
                        "chat_title": "T",
                        "date": NOW_TEXT,
                        "link": None,
                        "snippet": "s",
                    }
                ],
                "unverified_citations": ["[9]"],
                "model": "smart",
                "cached": True,
                "tool_calls": 2,
                "took_ms": 1500,
            }
        )
        answer = await agent.ask(api.AskRequest(question="q", conversation_id="c0", fresh=True))
        assert http.last.url.path == "/v1/ask"
        assert http.last.headers["x-actor"] == "tg:1"
        assert json.loads(http.last.content) == {
            "question": "q",
            "period": None,
            "chats": [],
            "tags": [],
            "conversation_id": "c0",
            "fresh": True,
        }
        assert answer.citations[0].link is None
        assert answer.unverified_citations == ["[9]"]
        assert answer.cached
        assert answer.took_ms == 1500
        assert answer.answer_id == 41

    @pytest.mark.parametrize(
        ("action", "wire", "reply", "expected"),
        [
            (api.RateAction.UP, "up", "up", api.Rating.UP),
            (api.RateAction.DOWN, "down", "down", api.Rating.DOWN),
            (api.RateAction.WITHDRAW, "none", None, None),
        ],
    )
    async def test_rating_an_answer_posts_the_button_and_reads_the_rating(
        self,
        agent: AgentClient,
        http: Recorder,
        action: api.RateAction,
        wire: str,
        reply: str | None,
        expected: api.Rating | None,
    ) -> None:
        http.add(json={"answer_id": 41, "rating": reply})
        answer = await agent.rate_answer(41, action)
        assert http.last.method == "POST"
        assert http.last.url.path == "/v1/answers/41/rating"
        assert http.last.headers["x-actor"] == "tg:1"
        assert json.loads(http.last.content) == {"rating": wire}
        assert (answer.answer_id, answer.rating) == (41, expected)

    async def test_rating_a_missing_answer_is_an_api_error(
        self, agent: AgentClient, http: Recorder
    ) -> None:
        http.add(status=404, json={"code": "not_found", "message": "there is no such answer"})
        with pytest.raises(ApiError) as caught:
            await agent.rate_answer(9, api.RateAction.UP)
        assert caught.value.code == "not_found"

    async def test_a_tool_call_wraps_the_arguments(
        self, agent: AgentClient, http: Recorder
    ) -> None:
        http.add(json={"tool": "list_sources", "result": {"a": 1}, "truncated": True, "took_ms": 3})
        response = await agent.call_tool("list_sources", {"x": 1})
        assert http.last.url.path == "/v1/tools/list_sources"
        assert json.loads(http.last.content) == {"args": {"x": 1}}
        assert response.truncated
        assert response.result == {"a": 1}

    async def test_search_messages_parses_a_page(self, agent: AgentClient, http: Recorder) -> None:
        page = {
            "hits": [SEARCH_HIT],
            "total_estimate": 1,
            "period": {"from": NOW_TEXT, "to": NOW_TEXT, "label": "last week"},
            "took_ms": 5,
        }
        http.add(json={"tool": "search_messages", "result": page, "truncated": False, "took_ms": 5})
        result = await agent.search_messages({"query": "q"})
        assert result.hits[0].snippet == "a «match» here"
        assert result.period is not None
        assert result.period.label == "last week"

    @pytest.mark.parametrize("shape", ["list", "items"])
    async def test_hot_topics_accepts_a_list_or_an_items_object(
        self, agent: AgentClient, http: Recorder, shape: str
    ) -> None:
        item = {
            "item_type": "thread",
            "item_id": "1",
            "title": "T",
            "score": 2.0,
            "messages": 5,
            "authors": 3,
            "chats": ["c"],
            "z_trend": None,
            "sample_links": [],
        }
        result: Any = [item] if shape == "list" else {"items": [item]}
        http.add(json={"tool": "hot_topics", "result": result, "truncated": False, "took_ms": 1})
        topics = await agent.hot_topics({"period": "last week", "k": 10})
        assert topics[0].title == "T"
        assert topics[0].z_trend is None

    async def test_hot_topics_rejects_other_shapes(
        self, agent: AgentClient, http: Recorder
    ) -> None:
        http.add(json={"tool": "hot_topics", "result": "nope", "truncated": False, "took_ms": 1})
        with pytest.raises(ApiError):
            await agent.hot_topics({})

    async def test_agent_errors_are_typed_too(self, agent: AgentClient, http: Recorder) -> None:
        http.add(500, json={"code": "internal", "message": "boom"})
        with pytest.raises(ApiError):
            await agent.ask(api.AskRequest(question="q"))

    async def test_for_actor(self, agent: AgentClient, http: Recorder) -> None:
        http.add(json={"tool": "t", "result": None})
        await agent.for_actor("tg:9").call_tool("t", {})
        assert http.last.headers["x-actor"] == "tg:9"


def test_segment_encodes_everything() -> None:
    assert segment("a/b c") == "a%2Fb%20c"
    assert segment(5) == "5"


class TestDtoDefaults:
    def test_optional_and_defaulted_fields_follow_serde(self) -> None:
        view = api.DigestView.model_validate(
            {
                "id": 1,
                "status": "draft",
                "target": "t",
                "period_from": NOW_TEXT,
                "period_to": NOW_TEXT,
                "created_at": NOW_TEXT,
            }
        )
        assert view.items == []
        assert view.published_ids == []
        assert view.telegraph_url is None
        assert api.Confirm().confirm is False
        assert api.TrimRequest(percent=5).confirm is False
        with pytest.raises(ValueError, match="percent"):
            api.TrimRequest(percent=101)

    def test_usage_and_reindex_use_the_from_alias(self) -> None:
        usage = api.UsageReport.model_validate(USAGE)
        assert usage.to_json_dict()["from"] == NOW_TEXT
        assert api.ReindexRequest.model_validate({"from": "x"}).to_json_dict()["from"] == "x"
