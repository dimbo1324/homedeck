import copy
import pickle
from pathlib import Path

import pytest

from homedeck_common.errors import MissingSecretError, SecretReadError
from homedeck_common.secrets import SecretStr, env_name, read_optional_secret, read_secret


class TestSecretStr:
    def test_it_never_prints_the_value(self) -> None:
        secret = SecretStr("hunter2")
        for rendered in (repr(secret), str(secret), f"{secret}", f"{secret!r}", "%s" % secret):  # noqa: UP031
            assert "hunter2" not in rendered
        assert str(secret) == "<redacted>"
        assert repr(secret) == "SecretStr(<redacted>)"

    def test_a_format_spec_still_redacts(self) -> None:
        assert f"{SecretStr('x'):>12}" == "   <redacted>"

    def test_expose_is_the_only_way_out(self) -> None:
        assert SecretStr("v").expose() == "v"

    def test_equality_hash_and_truthiness(self) -> None:
        assert SecretStr("a") == SecretStr("a")
        assert SecretStr("a") != SecretStr("b")
        assert SecretStr("a") != "a"
        assert len({SecretStr("a"), SecretStr("a")}) == 1
        assert SecretStr("a")
        assert not SecretStr("")
        assert SecretStr("").is_empty()

    def test_it_cannot_be_pickled_or_copied(self) -> None:
        with pytest.raises(TypeError):
            pickle.dumps(SecretStr("x"))
        with pytest.raises(TypeError):
            copy.deepcopy(SecretStr("x"))


class TestLookupOrder:
    def test_env_name(self) -> None:
        assert env_name("nats-password") == "NATS_PASSWORD"
        assert env_name("a.b") == "A_B"

    def test_docker_secret_beats_file_variable_and_plain_variable(self, tmp_path: Path) -> None:
        (tmp_path / "token").write_text("  from-docker \n", encoding="utf-8")
        other = tmp_path / "other"
        other.write_text("from-file", encoding="utf-8")
        env = {"TOKEN_FILE": str(other), "TOKEN": "from-env"}
        assert read_secret("token", environ=env, secrets_dir=tmp_path).expose() == "from-docker"

    def test_file_variable_beats_plain_variable(self, tmp_path: Path) -> None:
        other = tmp_path / "other"
        other.write_text("from-file\n", encoding="utf-8")
        env = {"TOKEN_FILE": str(other), "TOKEN": "from-env"}
        assert read_secret("token", environ=env, secrets_dir=tmp_path).expose() == "from-file"

    def test_plain_variable_is_last_and_trimmed(self, tmp_path: Path) -> None:
        assert (
            read_secret("token", environ={"TOKEN": "  v "}, secrets_dir=tmp_path).expose() == "v"
        )

    def test_nothing_configured_is_none_for_optional(self, tmp_path: Path) -> None:
        assert read_optional_secret("token", environ={}, secrets_dir=tmp_path) is None
        assert read_optional_secret("token", environ={"TOKEN": "  "}, secrets_dir=tmp_path) is None

    def test_missing_required_names_the_places_but_no_value(self, tmp_path: Path) -> None:
        with pytest.raises(MissingSecretError) as raised:
            read_secret("bot_token", environ={}, secrets_dir=tmp_path)
        assert "BOT_TOKEN" in str(raised.value)
        assert "bot_token" in str(raised.value)

    def test_a_configured_but_unreadable_file_is_an_error(self, tmp_path: Path) -> None:
        env = {"TOKEN_FILE": str(tmp_path / "does-not-exist")}
        with pytest.raises(SecretReadError):
            read_optional_secret("token", environ=env, secrets_dir=tmp_path)

    def test_a_directory_instead_of_a_file_is_an_error(self, tmp_path: Path) -> None:
        env = {"TOKEN_FILE": str(tmp_path)}
        with pytest.raises(SecretReadError):
            read_secret("token", environ=env, secrets_dir=tmp_path / "none")

    def test_uses_the_process_environment_by_default(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        monkeypatch.setenv("SOME_SECRET", "fromproc")
        assert read_secret("some_secret", secrets_dir=tmp_path).expose() == "fromproc"
