"""Where a service finds its data, its peers and its secrets (`env.rs`), and the owner's
`server.toml` (`config.rs`)."""

import ipaddress
import os
import tomllib
from collections.abc import Mapping
from dataclasses import dataclass, field
from enum import StrEnum
from pathlib import Path
from typing import Final, Self
from urllib.parse import quote
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from pydantic import BaseModel, ConfigDict, Field, ValidationError, model_validator

from homedeck_common.errors import ConfigError
from homedeck_common.secrets import SecretStr, read_optional_secret, read_secret

DEFAULT_TIMEZONE = "America/Montevideo"
MAX_RETENTION_DAYS = 36_500


class SecretNames:
    PG_PASSWORD = "pg_password"  # noqa: S105
    NATS_PASSWORD = "nats_password"  # noqa: S105
    INTERNAL_TOKEN = "internal_token"  # noqa: S105
    MCP_TOKEN = "mcp_token"  # noqa: S105
    LITELLM_KEY = "litellm_key"
    TG_API_ID = "tg_api_id"
    TG_API_HASH = "tg_api_hash"
    BOT_TOKEN = "bot_token"  # noqa: S105


def _string_var(env: Mapping[str, str], name: str, default: str) -> str:
    value = env.get(name, "")
    return value if value.strip() else default


def _int_var(env: Mapping[str, str], name: str, default: str, low: int, high: int) -> int:
    raw = _string_var(env, name, default)
    try:
        value = int(raw)
    except ValueError as error:
        raise ConfigError(f"environment variable {name} is not valid: not an integer") from error
    if not low <= value <= high:
        raise ConfigError(f"environment variable {name} is not valid: out of range")
    return value


@dataclass(frozen=True, slots=True)
class DataPaths:
    archive: Path
    config: Path
    exports: Path
    backups: Path
    models: Path
    session: Path

    @classmethod
    def from_env(cls, environ: Mapping[str, str] | None = None) -> Self:
        env = os.environ if environ is None else environ
        return cls(
            archive=Path(_string_var(env, "HOMEDECK_ARCHIVE_DIR", "/data/archive")),
            config=Path(_string_var(env, "HOMEDECK_CONFIG_DIR", "/data/config")),
            exports=Path(_string_var(env, "HOMEDECK_EXPORTS_DIR", "/data/exports")),
            backups=Path(_string_var(env, "HOMEDECK_BACKUPS_DIR", "/data/backups")),
            models=Path(_string_var(env, "HOMEDECK_MODELS_DIR", "/data/models")),
            session=Path(_string_var(env, "HOMEDECK_SESSION_DIR", "/data/session")),
        )

    def server_toml(self) -> Path:
        return self.config / "server.toml"

    def interests_toml(self) -> Path:
        return self.config / "interests.toml"

    def presets_toml(self) -> Path:
        return self.config / "presets.toml"

    def chats_toml(self) -> Path:
        return self.config / "chats.toml"

    def telegram_json(self) -> Path:
        return self.config / "telegram.json"

    def digests_dir(self) -> Path:
        return self.exports / "digests"


@dataclass(frozen=True, slots=True)
class NatsEnv:
    url: str
    user: str | None
    password: SecretStr | None


@dataclass(frozen=True, slots=True)
class PostgresEnv:
    host: str
    port: int
    user: str
    database: str
    password: SecretStr
    max_connections: int

    def url(self) -> SecretStr:
        """The connection string. Holds the password: never log it."""
        password = quote(self.password.expose(), safe="-._~")
        return SecretStr(
            f"postgres://{self.user}:{password}@{self.host}:{self.port}/{self.database}"
        )


@dataclass(frozen=True, slots=True)
class HttpAddr:
    host: str
    port: int

    @classmethod
    def parse(cls, value: str) -> Self:
        host, port_text = _split_host_port(value)
        try:
            ipaddress.ip_address(host)
            port = int(port_text)
        except ValueError as error:
            raise ConfigError(
                f"environment variable HOMEDECK_HTTP_ADDR is not valid: {value!r}"
            ) from error
        if not 0 <= port <= 65535:
            raise ConfigError("environment variable HOMEDECK_HTTP_ADDR is not valid: bad port")
        return cls(host=host, port=port)

    def __str__(self) -> str:
        return f"[{self.host}]:{self.port}" if ":" in self.host else f"{self.host}:{self.port}"


def _split_host_port(value: str) -> tuple[str, str]:
    if value.startswith("["):
        host, closing, rest = value[1:].partition("]")
        if not closing or not rest.startswith(":"):
            raise ConfigError(f"environment variable HOMEDECK_HTTP_ADDR is not valid: {value!r}")
        return host, rest[1:]
    host, colon, port = value.rpartition(":")
    if not colon:
        raise ConfigError(f"environment variable HOMEDECK_HTTP_ADDR is not valid: {value!r}")
    return host, port


@dataclass(frozen=True, slots=True)
class ServiceEnv:
    service: str
    paths: DataPaths
    nats: NatsEnv
    http_addr: HttpAddr
    control_api_url: str
    agent_url: str
    litellm_url: str
    valkey_url: str
    _environ: Mapping[str, str] = field(repr=False)

    @classmethod
    def from_env(cls, service: str, environ: Mapping[str, str] | None = None) -> Self:
        env: Mapping[str, str] = os.environ if environ is None else environ
        user = env.get("NATS_USER", "")
        return cls(
            service=service,
            paths=DataPaths.from_env(env),
            nats=NatsEnv(
                url=_string_var(env, "NATS_URL", "nats://nats:4222"),
                user=user or None,
                password=read_optional_secret(SecretNames.NATS_PASSWORD, environ=env),
            ),
            http_addr=HttpAddr.parse(_string_var(env, "HOMEDECK_HTTP_ADDR", "0.0.0.0:8080")),
            control_api_url=_string_var(env, "CONTROL_API_URL", "http://control-api:8080"),
            agent_url=_string_var(env, "AGENT_URL", "http://agent:8080"),
            litellm_url=_string_var(env, "LITELLM_URL", "http://litellm:4000"),
            valkey_url=_string_var(env, "VALKEY_URL", "redis://valkey:6379"),
            _environ=dict(env),
        )

    def postgres(self) -> PostgresEnv:
        """Only services on the `core` network call this; the linker has no database."""
        env = self._environ
        return PostgresEnv(
            host=_string_var(env, "PGHOST", "postgres"),
            port=_int_var(env, "PGPORT", "5432", 1, 65535),
            user=_string_var(env, "PGUSER", "homedeck"),
            database=_string_var(env, "PGDATABASE", "homedeck"),
            password=read_secret(SecretNames.PG_PASSWORD, environ=env),
            max_connections=_int_var(env, "PG_MAX_CONNECTIONS", "8", 1, 1000),
        )

    def secret(self, name: str) -> SecretStr:
        return read_secret(name, environ=self._environ)

    def internal_token(self) -> SecretStr:
        return self.secret(SecretNames.INTERNAL_TOKEN)

    def litellm_key(self) -> SecretStr:
        return self.secret(SecretNames.LITELLM_KEY)


class _Section(BaseModel):
    model_config = ConfigDict(extra="ignore")


class OwnerConfig(_Section):
    telegram_ids: list[int] = Field(default_factory=list[int])
    timezone: str = DEFAULT_TIMEZONE


class DigestMode(StrEnum):
    MANUAL = "manual"
    AUTO = "auto"


class DigestSchedule(_Section):
    name: str = "weekly"
    cron: str = "0 0 10 * * Sun"
    period_days: int = 7
    chats_tags: list[str] = Field(default_factory=list[str])
    target: str = ""
    enabled: bool = True


class DigestConfig(_Section):
    mode: DigestMode = DigestMode.MANUAL
    auto_publish_after_hours: int = 6
    default_target: str = ""
    top_n: int = 7
    max_per_chat: int = 3
    central_messages: int = 20
    mmr_lambda: float = 0.7
    schedule: list[DigestSchedule] = Field(default_factory=lambda: [DigestSchedule()])


class HotWeights(_Section):
    msgs: float = 1.0
    authors: float = 1.5
    replies: float = 1.0
    views: float = 0.5
    forwards: float = 0.5
    reactions: float = 0.5
    spread: float = 1.0
    trend: float = 1.0
    relevance: float = 2.0


class HotPenalties(_Section):
    spam: float = 3.0
    service: float = 5.0
    stickers_only: float = 5.0


class HotConfig(_Section):
    weights: HotWeights = Field(default_factory=HotWeights)
    penalties: HotPenalties = Field(default_factory=HotPenalties)
    trend_weeks: int = 8


class RelevanceConfig(_Section):
    threshold: float = 0.45


class GpuConfig(_Section):
    night_window: str = "01:00-07:00"
    voice_max_minutes_daytime: int = 20


class LinkerConfig(_Section):
    timeout_s: int = 15
    max_bytes: int = 5_000_000
    max_redirects: int = 5
    per_domain_interval_s: float = 2.0
    max_text_chars: int = 20_000
    js_fallback_below_chars: int = 300
    youtube_audio: bool = False


class SearchConfig(_Section):
    rrf_k: float = 60.0
    max_results: int = 50
    max_chars_per_result: int = 1500
    cache_seconds: int = 60


class AgentConfig(_Section):
    max_rounds: int = 8
    answer_timeout_s: int = 60
    tool_output_token_budget: int = 6000
    answer_cache_similarity: float = 0.92
    answer_cache_hours: int = 24


DAY_ZONE_UTC: Final = "utc"
DAY_ZONE_OWNER: Final = "owner"
_CLOUD_ALIASES: Final = frozenset({"smart", "small"})
_LOCAL_ALIASES: Final = frozenset({"local-small", "smart-local"})


class SpendingConfig(_Section):
    """`[spending]` (`config/spending.rs`): the daily token limit of paid model aliases.

    An alias not in `paid_aliases` is never limited, only counted. A paid alias is limited to
    `limits[alias]`, or to `daily_tokens` without an entry of its own; a limit of 0 (or none)
    means no limit: counted, never refused.
    """

    paid_aliases: list[str] = Field(default_factory=list[str])
    daily_tokens: int = Field(default=0, ge=0)
    limits: dict[str, int] = Field(default_factory=dict[str, int])
    warn_percent: int = 80
    exhausted_after_fallbacks: int = 2
    day_zone: str = DAY_ZONE_UTC

    @model_validator(mode="after")
    def _validate(self) -> Self:
        for alias in [*self.paid_aliases, *self.limits]:
            if alias in _LOCAL_ALIASES:
                raise ValueError(f"spending: `{alias}` is local and is never limited")
            if alias not in _CLOUD_ALIASES:
                raise ValueError(f"spending: `{alias}` is not a model alias")
        for alias, limit in self.limits.items():
            if alias not in self.paid_aliases:
                raise ValueError(
                    f"spending: a limit is set for `{alias}`, which is not in paid_aliases"
                )
            if limit < 0:
                raise ValueError(f"spending: the limit of `{alias}` is negative")
        if not 1 <= self.warn_percent <= 99:
            raise ValueError("spending.warn_percent must be between 1 and 99")
        if self.exhausted_after_fallbacks < 1:
            raise ValueError("spending.exhausted_after_fallbacks must be at least 1")
        if self.day_zone not in (DAY_ZONE_UTC, DAY_ZONE_OWNER):
            try:
                ZoneInfo(self.day_zone)
            except (ZoneInfoNotFoundError, ValueError, OSError) as error:
                raise ValueError(
                    f"spending.day_zone `{self.day_zone}` is not `utc`, `owner` or an IANA zone"
                ) from error
        return self

    def is_paid(self, alias: str) -> bool:
        return alias in self.paid_aliases

    def limit_for(self, alias: str) -> int | None:
        """The day's token limit of an alias, or None when it has none."""
        if not self.is_paid(alias):
            return None
        limit = self.limits.get(alias, self.daily_tokens)
        return limit if limit > 0 else None

    def warn_at(self, limit: int) -> int:
        return limit * self.warn_percent // 100


class RetentionConfig(_Section):
    """`[retention]` (`config/retention.rs`): how long each kind of data is kept."""

    backups: int | None = None
    log_archives: int | None = None
    link_pages_days: int = 30
    transcripts_days: int = 0
    figures_days: int = 0
    reports_days: int = 0
    spending_days: int = 0

    @model_validator(mode="after")
    def _validate(self) -> Self:
        if self.backups is not None and self.backups < 1:
            raise ValueError("retention.backups must be at least 1")
        if self.log_archives is not None and self.log_archives < 0:
            raise ValueError("retention.log_archives must not be negative")
        if self.link_pages_days < 1:
            raise ValueError("retention.link_pages_days must be at least 1")
        for name in ("transcripts_days", "figures_days", "reports_days", "spending_days"):
            if not 0 <= getattr(self, name) <= MAX_RETENTION_DAYS:
                raise ValueError(f"retention.{name} must be between 0 and {MAX_RETENTION_DAYS}")
        if self.link_pages_days > MAX_RETENTION_DAYS:
            raise ValueError(f"retention.link_pages_days must be at most {MAX_RETENTION_DAYS}")
        return self


class BackupConfig(_Section):
    """`[backup]` (`config.rs`): only the keys the retention fallbacks read."""

    keep: int = 14
    keep_logs: int = 0


class ScheduleOverride(_Section):
    name: str
    cron: str | None = None
    enabled: bool | None = None


class ServerConfig(_Section):
    owner: OwnerConfig = Field(default_factory=OwnerConfig)
    digest: DigestConfig = Field(default_factory=DigestConfig)
    hot: HotConfig = Field(default_factory=HotConfig)
    relevance: RelevanceConfig = Field(default_factory=RelevanceConfig)
    gpu: GpuConfig = Field(default_factory=GpuConfig)
    linker: LinkerConfig = Field(default_factory=LinkerConfig)
    search: SearchConfig = Field(default_factory=SearchConfig)
    agent: AgentConfig = Field(default_factory=AgentConfig)
    spending: SpendingConfig = Field(default_factory=SpendingConfig)
    backup: BackupConfig = Field(default_factory=BackupConfig)
    retention: RetentionConfig = Field(default_factory=RetentionConfig)
    schedules: list[ScheduleOverride] = Field(default_factory=list[ScheduleOverride])

    @model_validator(mode="after")
    def _validate(self) -> Self:
        try:
            ZoneInfo(self.owner.timezone)
        except (ZoneInfoNotFoundError, ValueError, OSError) as error:
            raise ValueError(
                f"owner.timezone `{self.owner.timezone}` is not an IANA zone"
            ) from error
        if not 0.0 <= self.relevance.threshold <= 1.0:
            raise ValueError("relevance.threshold must be between 0 and 1")
        if self.digest.top_n == 0 or self.digest.max_per_chat == 0:
            raise ValueError("digest.top_n and digest.max_per_chat must be at least 1")
        return self

    @classmethod
    def load(cls, path: Path) -> Self:
        """A missing file is the defaults; a file that does not parse is an error, since
        silently running on defaults would e.g. drop the owner list."""
        try:
            text = path.read_text(encoding="utf-8")
        except FileNotFoundError:
            return cls()
        except OSError as error:
            raise ConfigError(f"could not read {path}: {error.strerror or 'I/O error'}") from error
        try:
            return cls.model_validate(tomllib.loads(text))
        except (tomllib.TOMLDecodeError, ValidationError) as error:
            raise ConfigError(f"{path}: {error}") from error

    def backups_kept(self) -> int:
        """`[retention] backups`, else `[backup] keep`."""
        return self.retention.backups if self.retention.backups is not None else self.backup.keep

    def log_archives_kept(self) -> int:
        """`[retention] log_archives`, else `[backup] keep_logs` (0 is all)."""
        found = self.retention.log_archives
        return found if found is not None else self.backup.keep_logs

    def timezone(self) -> ZoneInfo:
        try:
            return ZoneInfo(self.owner.timezone)
        except (ZoneInfoNotFoundError, ValueError, OSError):
            return ZoneInfo("UTC")

    def spending_zone(self) -> ZoneInfo:
        """The zone whose midnight starts the spending guard's day."""
        name = self.spending.day_zone
        if name == DAY_ZONE_OWNER:
            return self.timezone()
        if name == DAY_ZONE_UTC:
            return ZoneInfo("UTC")
        try:
            return ZoneInfo(name)
        except (ZoneInfoNotFoundError, ValueError, OSError):
            return ZoneInfo("UTC")

    def is_owner(self, telegram_id: int) -> bool:
        return telegram_id in self.owner.telegram_ids
