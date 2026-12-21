import re
from pathlib import Path
from zoneinfo import ZoneInfo

import pytest

from homedeck_common.errors import ConfigError, MissingSecretError
from homedeck_common.secrets import SecretStr
from homedeck_common.settings import (
    DataPaths,
    DigestMode,
    HotConfig,
    HttpAddr,
    PostgresEnv,
    ServerConfig,
    ServiceEnv,
)

SERVER_DIR = Path(__file__).resolve().parents[3]
ENV_RS = SERVER_DIR / "crates" / "server-common" / "src" / "env.rs"
EXAMPLE_TOML = SERVER_DIR / "deploy" / "config" / "server.toml.example"


def env_with(**extra: str) -> dict[str, str]:
    return {"PG_PASSWORD": "pw", **extra}


class TestServiceEnvDefaults:
    def test_every_default_matches_the_rust_source(self) -> None:
        source = ENV_RS.read_text(encoding="utf-8")
        rust = dict(re.findall(r'(?:string_var|path_var)\("([A-Z_]+)",\s*"([^"]*)"\)', source))
        env = ServiceEnv.from_env("svc", {})
        python_defaults = {
            "HOMEDECK_ARCHIVE_DIR": env.paths.archive,
            "HOMEDECK_CONFIG_DIR": env.paths.config,
            "HOMEDECK_EXPORTS_DIR": env.paths.exports,
            "HOMEDECK_BACKUPS_DIR": env.paths.backups,
            "HOMEDECK_MODELS_DIR": env.paths.models,
            "HOMEDECK_SESSION_DIR": env.paths.session,
            "HOMEDECK_HTTP_ADDR": str(env.http_addr),
            "NATS_URL": env.nats.url,
            "CONTROL_API_URL": env.control_api_url,
            "AGENT_URL": env.agent_url,
            "LITELLM_URL": env.litellm_url,
            "VALKEY_URL": env.valkey_url,
        }
        postgres = ServiceEnv.from_env("svc", env_with()).postgres()
        python_defaults.update(
            {
                "PGPORT": str(postgres.port),
                "PG_MAX_CONNECTIONS": str(postgres.max_connections),
                "PGHOST": postgres.host,
                "PGUSER": postgres.user,
                "PGDATABASE": postgres.database,
            }
        )
        assert set(rust) == set(python_defaults), "a variable was added on one side only"
        for name, default in rust.items():
            expected = Path(default) if isinstance(python_defaults[name], Path) else default
            assert python_defaults[name] == expected, name

    def test_blank_values_fall_back_to_defaults(self) -> None:
        env = ServiceEnv.from_env("svc", {"NATS_URL": "   ", "AGENT_URL": ""})
        assert env.nats.url == "nats://nats:4222"
        assert env.agent_url == "http://agent:8080"

    def test_overrides_are_used(self) -> None:
        env = ServiceEnv.from_env(
            "svc",
            {
                "NATS_URL": "nats://x:1",
                "NATS_USER": "svc",
                "NATS_PASSWORD": "secret",
                "HOMEDECK_HTTP_ADDR": "127.0.0.1:9000",
                "HOMEDECK_ARCHIVE_DIR": "/a",
                "VALKEY_URL": "redis://v:1",
            },
        )
        assert env.service == "svc"
        assert env.nats.url == "nats://x:1"
        assert env.nats.user == "svc"
        assert env.nats.password is not None
        assert env.nats.password.expose() == "secret"
        assert env.http_addr == HttpAddr("127.0.0.1", 9000)
        assert env.paths.archive == Path("/a")
        assert env.valkey_url == "redis://v:1"

    def test_no_nats_credentials_means_none(self) -> None:
        env = ServiceEnv.from_env("svc", {})
        assert env.nats.user is None
        assert env.nats.password is None

    def test_repr_never_shows_a_secret(self) -> None:
        env = ServiceEnv.from_env("svc", {"NATS_PASSWORD": "hunter2", "PG_PASSWORD": "hunter3"})
        assert "hunter" not in repr(env)
        assert "hunter" not in repr(env.postgres())


class TestHttpAddr:
    def test_parses_ipv4_and_ipv6(self) -> None:
        assert HttpAddr.parse("0.0.0.0:8080") == HttpAddr("0.0.0.0", 8080)  # noqa: S104
        assert HttpAddr.parse("[::1]:9000") == HttpAddr("::1", 9000)

    def test_renders_back(self) -> None:
        assert str(HttpAddr("::1", 9000)) == "[::1]:9000"
        assert str(HttpAddr("127.0.0.1", 1)) == "127.0.0.1:1"

    @pytest.mark.parametrize(
        "value",
        ["localhost:80", "0.0.0.0", "0.0.0.0:99999", "0.0.0.0:abc", "[::1]9000", "[::1:9000"],  # noqa: S104
    )
    def test_rejects_what_rust_would_reject(self, value: str) -> None:
        with pytest.raises(ConfigError):
            HttpAddr.parse(value)

    def test_a_bad_address_stops_from_env(self) -> None:
        with pytest.raises(ConfigError):
            ServiceEnv.from_env("svc", {"HOMEDECK_HTTP_ADDR": "nope"})


class TestPostgresEnv:
    def test_defaults(self) -> None:
        pg = ServiceEnv.from_env("svc", env_with()).postgres()
        assert (pg.host, pg.port, pg.user, pg.database, pg.max_connections) == (
            "postgres",
            5432,
            "homedeck",
            "homedeck",
            8,
        )

    def test_missing_password_is_an_error(self) -> None:
        with pytest.raises(MissingSecretError):
            ServiceEnv.from_env("svc", {}).postgres()

    @pytest.mark.parametrize(
        ("variable", "value"), [("PGPORT", "x"), ("PGPORT", "0"), ("PG_MAX_CONNECTIONS", "0")]
    )
    def test_bad_numbers_are_config_errors(self, variable: str, value: str) -> None:
        with pytest.raises(ConfigError):
            ServiceEnv.from_env("svc", env_with(**{variable: value})).postgres()

    def test_url_percent_encodes_the_password(self) -> None:
        pg = PostgresEnv("h", 1, "u", "d", SecretStr("p@ss:w/rd~"), 1)
        assert pg.url().expose() == "postgres://u:p%40ss%3Aw%2Frd~@h:1/d"
        assert "p@ss" not in str(pg.url())

    def test_token_helpers_read_secrets(self) -> None:
        env = ServiceEnv.from_env("svc", {"INTERNAL_TOKEN": "t", "LITELLM_KEY": "k"})
        assert env.internal_token().expose() == "t"
        assert env.litellm_key().expose() == "k"
        assert env.secret("internal_token").expose() == "t"


class TestDataPaths:
    def test_file_names(self) -> None:
        paths = DataPaths.from_env({"HOMEDECK_CONFIG_DIR": "/c", "HOMEDECK_EXPORTS_DIR": "/e"})
        assert paths.server_toml() == Path("/c/server.toml")
        assert paths.interests_toml() == Path("/c/interests.toml")
        assert paths.presets_toml() == Path("/c/presets.toml")
        assert paths.chats_toml() == Path("/c/chats.toml")
        assert paths.telegram_json() == Path("/c/telegram.json")
        assert paths.digests_dir() == Path("/e/digests")


class TestServerConfigExample:
    def test_the_shipped_example_parses(self) -> None:
        config = ServerConfig.load(EXAMPLE_TOML)
        assert config.owner.telegram_ids == [123456789]
        assert config.owner.timezone == "America/Montevideo"
        assert config.digest.mode is DigestMode.MANUAL
        assert config.digest.default_target == "@my_digest_channel"
        assert config.digest.schedule[0].chats_tags == ["banks", "docs", "rent"]
        assert config.digest.schedule[0].cron == "0 0 10 * * Sun"
        assert config.hot.trend_weeks == 8
        assert config.hot.weights.authors == 1.5
        assert config.hot.penalties.stickers_only == 5.0
        assert config.relevance.threshold == 0.45
        assert config.linker.max_bytes == 5_000_000
        assert config.search.rrf_k == 60.0
        assert config.agent.answer_cache_similarity == pytest.approx(0.92)
        assert config.schedules == []

    def test_example_equals_the_defaults_where_it_repeats_them(self) -> None:
        example, default = ServerConfig.load(EXAMPLE_TOML), ServerConfig()
        for section in (
            "hot",
            "relevance",
            "gpu",
            "linker",
            "search",
            "agent",
            "spending",
            "retention",
        ):
            assert getattr(example, section) == getattr(default, section), section


class TestServerConfig:
    def test_missing_file_is_the_defaults(self, tmp_path: Path) -> None:
        config = ServerConfig.load(tmp_path / "absent.toml")
        assert config.owner.telegram_ids == []
        assert config.owner.timezone == "America/Montevideo"
        assert config.digest.top_n == 7
        assert config.digest.default_target == ""
        assert len(config.digest.schedule) == 1
        assert HotConfig().trend_weeks == 8

    def test_documented_defaults(self) -> None:
        config = ServerConfig()
        assert (config.digest.auto_publish_after_hours, config.digest.max_per_chat) == (6, 3)
        assert (config.digest.central_messages, config.digest.mmr_lambda) == (20, 0.7)
        assert config.gpu.night_window == "01:00-07:00"
        assert config.gpu.voice_max_minutes_daytime == 20
        assert config.agent.max_rounds == 8
        assert config.agent.answer_timeout_s == 60
        assert config.search.max_results == 50
        assert config.linker.per_domain_interval_s == 2.0
        assert config.linker.youtube_audio is False

    def test_schedule_overrides_parse(self, tmp_path: Path) -> None:
        path = tmp_path / "s.toml"
        path.write_text('[[schedules]]\nname = "golden"\nenabled = true\n', encoding="utf-8")
        config = ServerConfig.load(path)
        assert config.schedules[0].name == "golden"
        assert config.schedules[0].cron is None
        assert config.schedules[0].enabled is True

    def test_unknown_keys_are_ignored(self, tmp_path: Path) -> None:
        path = tmp_path / "s.toml"
        path.write_text(
            '[owner]\ntelegram_ids = [1]\nfuture = "x"\n[brand_new]\na = 1\n', encoding="utf-8"
        )
        assert ServerConfig.load(path).owner.telegram_ids == [1]

    @pytest.mark.parametrize(
        "body",
        [
            "[owner\n",
            '[owner]\ntimezone = "Mars/Olympus"\n',
            "[relevance]\nthreshold = 1.5\n",
            "[relevance]\nthreshold = -0.1\n",
            "[digest]\ntop_n = 0\n",
            "[digest]\nmax_per_chat = 0\n",
            '[digest]\nmode = "sometimes"\n',
            '[owner]\ntelegram_ids = "x"\n',
        ],
    )
    def test_a_file_that_does_not_parse_is_an_error_not_defaults(
        self, tmp_path: Path, body: str
    ) -> None:
        path = tmp_path / "s.toml"
        path.write_text(body, encoding="utf-8")
        with pytest.raises(ConfigError):
            ServerConfig.load(path)

    def test_an_unreadable_path_is_a_config_error(self, tmp_path: Path) -> None:
        with pytest.raises(ConfigError):
            ServerConfig.load(tmp_path)

    def test_owner_and_timezone_helpers(self, tmp_path: Path) -> None:
        path = tmp_path / "s.toml"
        path.write_text('[owner]\ntelegram_ids = [5, 6]\ntimezone = "UTC"\n', encoding="utf-8")
        config = ServerConfig.load(path)
        assert config.is_owner(5)
        assert config.is_owner(6)
        assert not config.is_owner(7)
        assert config.timezone() == ZoneInfo("UTC")

    def test_digest_mode_values(self) -> None:
        assert DigestMode("manual") is DigestMode.MANUAL
        assert DigestMode.AUTO.value == "auto"


class TestSpendingConfig:
    def write(self, tmp_path: Path, body: str) -> Path:
        path = tmp_path / "s.toml"
        path.write_text(body, encoding="utf-8")
        return path

    def test_by_default_nothing_is_paid_and_nothing_is_limited(self) -> None:
        config = ServerConfig().spending
        assert config.limit_for("smart") is None
        assert config.limit_for("small") is None
        assert (config.warn_percent, config.exhausted_after_fallbacks) == (80, 2)
        assert config.day_zone == "utc"

    def test_an_own_limit_beats_the_daily_figure_and_zero_means_no_limit(
        self, tmp_path: Path
    ) -> None:
        body = (
            '[spending]\npaid_aliases = ["smart", "small"]\ndaily_tokens = 1000\n'
            "[spending.limits]\nsmart = 250\nsmall = 0\n"
        )
        config = ServerConfig.load(self.write(tmp_path, body)).spending
        assert config.limit_for("smart") == 250
        assert config.limit_for("small") is None
        assert config.warn_at(250) == 200

    def test_a_free_alias_is_never_limited(self, tmp_path: Path) -> None:
        body = '[spending]\npaid_aliases = ["small"]\ndaily_tokens = 5\n'
        config = ServerConfig.load(self.write(tmp_path, body)).spending
        assert config.limit_for("smart") is None
        assert config.limit_for("small") == 5

    def test_the_day_zone_is_utc_the_owners_or_a_named_one(self, tmp_path: Path) -> None:
        owner = '[owner]\ntimezone = "America/Montevideo"\n'
        utc = ServerConfig.load(self.write(tmp_path, owner))
        assert utc.spending_zone() == ZoneInfo("UTC")
        own = ServerConfig.load(self.write(tmp_path, owner + '[spending]\nday_zone = "owner"\n'))
        assert own.spending_zone() == ZoneInfo("America/Montevideo")
        named = ServerConfig.load(self.write(tmp_path, '[spending]\nday_zone = "Europe/Berlin"\n'))
        assert named.spending_zone() == ZoneInfo("Europe/Berlin")

    @pytest.mark.parametrize(
        "body",
        [
            '[spending]\npaid_aliases = ["gpt"]\n',
            '[spending]\npaid_aliases = ["local-small"]\n',
            "[spending]\nwarn_percent = 0\n",
            "[spending]\nwarn_percent = 100\n",
            "[spending]\nexhausted_after_fallbacks = 0\n",
            '[spending]\nday_zone = "Mars/Olympus"\n',
            "[spending]\ndaily_tokens = -1\n",
            '[spending]\npaid_aliases = ["smart"]\n[spending.limits]\nsmall = 5\n',
            '[spending]\npaid_aliases = ["smart"]\n[spending.limits]\nsmart = -5\n',
        ],
    )
    def test_unusable_settings_are_a_config_error_not_a_silent_default(
        self, tmp_path: Path, body: str
    ) -> None:
        with pytest.raises(ConfigError):
            ServerConfig.load(self.write(tmp_path, body))


class TestRetention:
    def load(self, tmp_path: Path, text: str) -> ServerConfig:
        path = tmp_path / "server.toml"
        path.write_text(text, encoding="utf-8")
        return ServerConfig.load(path)

    def test_the_defaults_are_what_is_kept_today(self) -> None:
        config = ServerConfig()
        assert config.retention.link_pages_days == 30
        assert (config.backups_kept(), config.log_archives_kept()) == (14, 0)
        assert config.retention.transcripts_days == 0

    def test_the_old_backup_keys_work_and_the_new_section_wins(self, tmp_path: Path) -> None:
        old = self.load(tmp_path, "[backup]\nkeep = 3\nkeep_logs = 30\n")
        assert (old.backups_kept(), old.log_archives_kept()) == (3, 30)
        both = self.load(
            tmp_path,
            "[backup]\nkeep = 3\nkeep_logs = 30\n[retention]\nbackups = 5\nlog_archives = 0\n",
        )
        assert (both.backups_kept(), both.log_archives_kept()) == (5, 0)

    @pytest.mark.parametrize(
        "text",
        [
            "[retention]\nbackups = 0\n",
            "[retention]\nlink_pages_days = 0\n",
            "[retention]\nspending_days = 99999999\n",
            "[retention]\nlog_archives = -1\n",
        ],
    )
    def test_a_value_that_cannot_mean_anything_is_refused(self, tmp_path: Path, text: str) -> None:
        with pytest.raises(ConfigError):
            self.load(tmp_path, text)
