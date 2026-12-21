"""Async clients of the control API and the agent (`contracts/http/`). Every request carries
`Authorization: Bearer <internal_token>`, `X-Actor` and `X-Channel`; a failed call becomes
`ApiError`. Nothing a request body holds is ever logged."""

from typing import Any, Self, TypeVar, cast
from urllib.parse import quote

import httpx
from pydantic import BaseModel, ValidationError

from homedeck_common.api import (
    Accepted,
    AddChat,
    AddInterestExample,
    ApiErrorBody,
    AskRequest,
    AskResponse,
    AuditRecord,
    BackupResult,
    BotTokenReport,
    BuildDigest,
    ChatView,
    CheckRequest,
    CleanupOverview,
    CleanupPlan,
    CleanupPrepareRequest,
    CleanupResult,
    CleanupRunRequest,
    CleanupTarget,
    DigestFeedback,
    DigestModeUpdate,
    DigestModeView,
    DigestPublished,
    DigestRendering,
    DigestView,
    EditDigest,
    HotItem,
    InterestsView,
    JobView,
    LoginCode,
    LoginStart,
    LoginState,
    LogLines,
    MarkdownExportResult,
    MediaQueues,
    MorningReport,
    RateAction,
    RateRequest,
    RateResponse,
    RecheckRequest,
    ReindexRequest,
    RewriteDigest,
    SearchPage,
    SecretsReport,
    ServiceHealth,
    SettingsPatch,
    SettingsView,
    SpendingReport,
    StatusReport,
    StorageOverview,
    StorageSwitchPlan,
    StorageSwitchPrepareRequest,
    StorageSwitchResult,
    StorageSwitchRunRequest,
    ToolCallRequest,
    ToolCallResponse,
    TrimRequest,
    UpdateChat,
    UsageReport,
    WeeklyReport,
)
from homedeck_common.errors import ApiError
from homedeck_common.events import DigestStatus
from homedeck_common.logging import get_logger, trace_id
from homedeck_common.secrets import SecretStr
from homedeck_common.settings import DigestMode

log = get_logger(__name__)

M = TypeVar("M", bound=BaseModel)
DEFAULT_TIMEOUT = 20.0
ASK_TIMEOUT = 120.0


def segment(value: object) -> str:
    """One URL path segment, fully percent-encoded."""
    return quote(str(value), safe="")


class _Transport:
    def __init__(
        self,
        base_url: str,
        token: SecretStr,
        channel: str,
        timeout: float,
        client: httpx.AsyncClient | None,
    ) -> None:
        self.channel = channel
        self.owns_client = client is None
        self.client = client or httpx.AsyncClient(
            base_url=base_url.rstrip("/"),
            timeout=timeout,
            headers={"Authorization": f"Bearer {token.expose()}", "X-Channel": channel},
            follow_redirects=False,
        )

    async def call(
        self,
        method: str,
        path: str,
        actor: str,
        body: BaseModel | dict[str, Any] | None = None,
        params: dict[str, Any] | None = None,
        timeout: float | None = None,  # noqa: ASYNC109
    ) -> Any:
        payload: Any = None
        if isinstance(body, BaseModel):
            payload = body.model_dump(mode="json", by_alias=True)
        elif body is not None:
            payload = body
        try:
            response = await self.client.request(
                method,
                path,
                json=payload,
                params=params,
                headers={"X-Actor": actor, trace_id.HTTP_HEADER: trace_id.current_or_new()},
                timeout=timeout if timeout is not None else httpx.USE_CLIENT_DEFAULT,
            )
        except httpx.TimeoutException as error:
            raise ApiError(0, "timeout", "the service did not answer in time") from error
        except httpx.HTTPError as error:
            raise ApiError(
                0, "unavailable", f"cannot reach the service ({type(error).__name__})"
            ) from error
        if response.is_success:
            if not response.content:
                return None
            try:
                return response.json()
            except ValueError as error:
                raise ApiError(response.status_code, "protocol", "the reply is not JSON") from error
        raise _error_from(response)


def _error_from(response: httpx.Response) -> ApiError:
    try:
        body = ApiErrorBody.model_validate_json(response.content)
        return ApiError(response.status_code, body.code, body.message)
    except ValidationError:
        return ApiError(response.status_code, "protocol", f"HTTP {response.status_code}")


def _parse(model: type[M], data: Any) -> M:
    try:
        return model.model_validate(data)
    except ValidationError as error:
        raise ApiError(200, "protocol", f"unexpected reply shape ({model.__name__})") from error


def _parse_list(model: type[M], data: Any) -> list[M]:
    if not isinstance(data, list):
        raise ApiError(200, "protocol", f"expected a list of {model.__name__}")
    return [_parse(model, item) for item in cast("list[Any]", data)]


class ControlApiClient:
    """The control API, as one actor. `for_actor` shares the connection pool."""

    def __init__(self, transport: _Transport, actor: str) -> None:
        self._t = transport
        self.actor = actor

    @classmethod
    def create(
        cls,
        base_url: str,
        token: SecretStr,
        actor: str = "system",
        channel: str = "bot",
        timeout: float = DEFAULT_TIMEOUT,
        client: httpx.AsyncClient | None = None,
    ) -> Self:
        return cls(_Transport(base_url, token, channel, timeout, client), actor)

    def for_actor(self, actor: str) -> Self:
        return type(self)(self._t, actor)

    async def aclose(self) -> None:
        if self._t.owns_client:
            await self._t.client.aclose()

    async def _call(self, method: str, path: str, body: Any = None, **kwargs: Any) -> Any:
        return await self._t.call(method, path, self.actor, body, **kwargs)

    # --- status and chats ---

    async def status(self) -> StatusReport:
        return _parse(StatusReport, await self._call("GET", "/v1/status"))

    async def services(self) -> list[ServiceHealth]:
        return (await self.status()).services

    async def list_chats(self) -> list[ChatView]:
        return _parse_list(ChatView, await self._call("GET", "/v1/chats"))

    async def add_chat(self, body: AddChat) -> ChatView:
        return _parse(ChatView, await self._call("POST", "/v1/chats", body))

    async def update_chat(self, key: str, body: UpdateChat) -> ChatView:
        data = body.model_dump(mode="json", exclude_none=True)
        return _parse(ChatView, await self._call("PATCH", f"/v1/chats/{segment(key)}", data))

    async def delete_chat(self, key: str, confirm: bool) -> Accepted:
        data = await self._call("DELETE", f"/v1/chats/{segment(key)}", {"confirm": confirm})
        return _parse(Accepted, data)

    async def pause(self, key: str | None = None) -> Accepted:
        path = "/v1/collector/pause" if key is None else f"/v1/chats/{segment(key)}/pause"
        return _parse(Accepted, await self._call("POST", path))

    async def resume(self, key: str | None = None) -> Accepted:
        path = "/v1/collector/resume" if key is None else f"/v1/chats/{segment(key)}/resume"
        return _parse(Accepted, await self._call("POST", path))

    async def recheck(self, key: str, body: RecheckRequest | None = None) -> Accepted:
        data = await self._call(
            "POST", f"/v1/chats/{segment(key)}/recheck", body or RecheckRequest()
        )
        return _parse(Accepted, data)

    async def trim(self, percent: int, chat: str | None, confirm: bool) -> dict[str, Any]:
        body = TrimRequest(percent=percent, chat=chat, confirm=confirm)
        data = await self._call("POST", "/v1/collector/trim", body)
        return cast("dict[str, Any]", data) if isinstance(data, dict) else {}

    async def check(self, repair: bool = False) -> dict[str, Any]:
        data = await self._call("POST", "/v1/collector/check", CheckRequest(repair=repair))
        return cast("dict[str, Any]", data) if isinstance(data, dict) else {}

    # --- telegram account (the second password is `hdctl`'s alone) ---

    async def login_start(self, phone: str) -> LoginState:
        return _parse(
            LoginState,
            await self._call("POST", "/v1/telegram/login/start", LoginStart(phone=phone)),
        )

    async def login_code(self, code: str) -> LoginState:
        return _parse(
            LoginState, await self._call("POST", "/v1/telegram/login/code", LoginCode(code=code))
        )

    async def logout(self, confirm: bool) -> Accepted:
        return _parse(
            Accepted, await self._call("POST", "/v1/telegram/logout", {"confirm": confirm})
        )

    # --- digests ---

    async def list_digests(self, status: DigestStatus | None = None) -> list[DigestView]:
        params = None if status is None else {"status": status.value}
        return _parse_list(DigestView, await self._call("GET", "/v1/digests", params=params))

    async def get_digest(self, digest_id: int) -> DigestView:
        return _parse(DigestView, await self._call("GET", f"/v1/digests/{digest_id}"))

    async def rendering(self, digest_id: int) -> DigestRendering:
        return _parse(
            DigestRendering, await self._call("GET", f"/v1/digests/{digest_id}/rendering")
        )

    async def build_digest(self, body: BuildDigest) -> Accepted:
        return _parse(Accepted, await self._call("POST", "/v1/digests", body))

    async def approve_digest(self, digest_id: int) -> DigestView:
        return _parse(DigestView, await self._call("POST", f"/v1/digests/{digest_id}/approve"))

    async def publish_digest(self, digest_id: int) -> DigestView:
        return _parse(DigestView, await self._call("POST", f"/v1/digests/{digest_id}/publish"))

    async def reject_digest(self, digest_id: int) -> DigestView:
        return _parse(DigestView, await self._call("POST", f"/v1/digests/{digest_id}/reject"))

    async def rewrite_digest(self, digest_id: int, body: RewriteDigest) -> Accepted:
        return _parse(Accepted, await self._call("POST", f"/v1/digests/{digest_id}/rewrite", body))

    async def remove_digest_item(self, digest_id: int, item_no: int) -> DigestView:
        path = f"/v1/digests/{digest_id}/items/{item_no}/remove"
        return _parse(DigestView, await self._call("POST", path))

    async def edit_digest(self, digest_id: int, body: EditDigest) -> DigestView:
        return _parse(DigestView, await self._call("PUT", f"/v1/digests/{digest_id}/content", body))

    async def digest_feedback(self, digest_id: int, body: DigestFeedback) -> Accepted:
        return _parse(Accepted, await self._call("POST", f"/v1/digests/{digest_id}/feedback", body))

    async def mark_published(self, digest_id: int, body: DigestPublished) -> DigestView:
        return _parse(
            DigestView, await self._call("POST", f"/v1/digests/{digest_id}/published", body)
        )

    async def digest_mode(self) -> DigestModeView:
        return _parse(DigestModeView, await self._call("GET", "/v1/digests/mode"))

    async def set_digest_mode(
        self, mode: DigestMode, hours: int, confirm: bool = False
    ) -> DigestModeView:
        body = DigestModeUpdate(mode=mode, auto_publish_after_hours=hours, confirm=confirm)
        return _parse(DigestModeView, await self._call("PUT", "/v1/digests/mode", body))

    # --- jobs, maintenance, insight ---

    async def jobs(self) -> list[JobView]:
        return _parse_list(JobView, await self._call("GET", "/v1/jobs"))

    async def run_job(self, name: str) -> Accepted:
        return _parse(Accepted, await self._call("POST", f"/v1/jobs/{segment(name)}/run"))

    async def reindex(self, body: ReindexRequest) -> Accepted:
        return _parse(Accepted, await self._call("POST", "/v1/reindex", body))

    async def backup_now(self) -> BackupResult:
        return _parse(BackupResult, await self._call("POST", "/v1/backup", timeout=600.0))

    async def cleanup_overview(self) -> CleanupOverview:
        return _parse(CleanupOverview, await self._call("GET", "/v1/cleanup"))

    async def cleanup_prepare(self, targets: list[CleanupTarget]) -> CleanupPlan:
        body = CleanupPrepareRequest(targets=targets)
        return _parse(CleanupPlan, await self._call("POST", "/v1/cleanup/prepare", body))

    async def cleanup_run(self, token: str, phrase: str | None = None) -> CleanupResult:
        body = CleanupRunRequest(token=token, phrase=phrase)
        return _parse(
            CleanupResult, await self._call("POST", "/v1/cleanup/run", body, timeout=1200.0)
        )

    async def storage_overview(self) -> StorageOverview:
        return _parse(StorageOverview, await self._call("GET", "/v1/storage"))

    async def storage_prepare(
        self, number: int, only: list[str] | None = None
    ) -> StorageSwitchPlan:
        body = StorageSwitchPrepareRequest(number=number, only=only or [])
        return _parse(
            StorageSwitchPlan, await self._call("POST", "/v1/storage/switch/prepare", body)
        )

    async def storage_run(self, token: str) -> StorageSwitchResult:
        body = StorageSwitchRunRequest(token=token)
        return _parse(
            StorageSwitchResult,
            await self._call("POST", "/v1/storage/switch/run", body, timeout=1200.0),
        )

    async def morning_report(self, fresh: bool = False) -> MorningReport:
        params = {"fresh": "true"} if fresh else None
        return _parse(
            MorningReport,
            await self._call("GET", "/v1/reports/morning", params=params, timeout=300.0),
        )

    async def weekly_report(self, fresh: bool = False) -> WeeklyReport:
        params = {"fresh": "true"} if fresh else None
        return _parse(
            WeeklyReport,
            await self._call("GET", "/v1/reports/weekly", params=params, timeout=300.0),
        )

    async def media_queues(self) -> MediaQueues:
        return _parse(MediaQueues, await self._call("GET", "/v1/media/queues"))

    async def usage(self, period: str) -> UsageReport:
        return _parse(UsageReport, await self._call("GET", "/v1/usage", params={"period": period}))

    async def secrets(self) -> SecretsReport:
        return _parse(SecretsReport, await self._call("GET", "/v1/secrets"))

    async def report_bot_token(self, verdict: str) -> Accepted:
        body = BotTokenReport(verdict=verdict)
        return _parse(Accepted, await self._call("POST", "/v1/secrets/bot-token", body))

    async def export_markdown(self) -> MarkdownExportResult:
        return _parse(MarkdownExportResult, await self._call("POST", "/v1/export/markdown"))

    async def spending(self) -> SpendingReport:
        return _parse(SpendingReport, await self._call("GET", "/v1/spending"))

    async def interests(self) -> InterestsView:
        return _parse(InterestsView, await self._call("GET", "/v1/interests"))

    async def add_interest_example(self, body: AddInterestExample) -> Accepted:
        return _parse(Accepted, await self._call("POST", "/v1/interests/examples", body))

    async def logs(self, service: str, lines: int) -> LogLines:
        data = await self._call("GET", f"/v1/logs/{segment(service)}", params={"n": lines})
        return _parse(LogLines, data)

    async def restart_service(self, service: str, confirm: bool) -> Accepted:
        data = await self._call(
            "POST", f"/v1/services/{segment(service)}/restart", {"confirm": confirm}
        )
        return _parse(Accepted, data)

    async def settings(self) -> SettingsView:
        return _parse(SettingsView, await self._call("GET", "/v1/settings"))

    async def patch_settings(self, patch: SettingsPatch) -> SettingsView:
        return _parse(SettingsView, await self._call("PATCH", "/v1/settings", patch))

    async def audit(self, record: AuditRecord) -> None:
        await self._call("POST", "/v1/audit", record)


class AgentClient:
    """The agent's internal HTTP API."""

    def __init__(self, transport: _Transport, actor: str) -> None:
        self._t = transport
        self.actor = actor

    @classmethod
    def create(
        cls,
        base_url: str,
        token: SecretStr,
        actor: str = "system",
        channel: str = "bot",
        timeout: float = DEFAULT_TIMEOUT,
        client: httpx.AsyncClient | None = None,
    ) -> Self:
        return cls(_Transport(base_url, token, channel, timeout, client), actor)

    def for_actor(self, actor: str) -> Self:
        return type(self)(self._t, actor)

    async def aclose(self) -> None:
        if self._t.owns_client:
            await self._t.client.aclose()

    async def ask(self, request: AskRequest) -> AskResponse:
        data = await self._t.call("POST", "/v1/ask", self.actor, request, timeout=ASK_TIMEOUT)
        return _parse(AskResponse, data)

    async def rate_answer(self, answer_id: int, action: RateAction) -> RateResponse:
        data = await self._t.call(
            "POST",
            f"/v1/answers/{segment(answer_id)}/rating",
            self.actor,
            RateRequest(rating=action),
        )
        return _parse(RateResponse, data)

    async def call_tool(self, name: str, args: dict[str, Any]) -> ToolCallResponse:
        body = ToolCallRequest(args=args)
        data = await self._t.call(
            "POST", f"/v1/tools/{segment(name)}", self.actor, body, timeout=60.0
        )
        return _parse(ToolCallResponse, data)

    async def search_messages(self, args: dict[str, Any]) -> SearchPage:
        return _parse(SearchPage, (await self.call_tool("search_messages", args)).result)

    async def hot_topics(self, args: dict[str, Any]) -> list[HotItem]:
        result: Any = (await self.call_tool("hot_topics", args)).result
        if isinstance(result, dict) and "items" in result:
            result = cast("dict[str, Any]", result)["items"]
        return _parse_list(HotItem, result)
