"""Every container has a memory limit, and a machine profile only names limits that exist
(Q73 item 8)."""

import re
from pathlib import Path

DEPLOY = Path(__file__).resolve().parents[3] / "deploy"
LIMIT = re.compile(r"^    mem_limit: \$\{(MEM_[A-Z_]+):-([0-9]+[mg])\}$")


def services() -> dict[str, list[str]]:
    blocks: dict[str, list[str]] = {}
    current: list[str] | None = None
    in_services = False
    for line in (DEPLOY / "compose.yaml").read_text(encoding="utf-8").splitlines():
        if line == "services:":
            in_services = True
        elif line and not line[0].isspace() and not line.startswith("#"):
            in_services = False
        match = re.match(r"^  ([a-z-]+):$", line)
        if in_services and match:
            current = blocks.setdefault(match.group(1), [])
        elif in_services and current is not None:
            current.append(line)
    return blocks


def test_every_container_has_a_memory_limit_variable_with_a_default() -> None:
    blocks = services()
    assert len(blocks) >= 19
    for name, lines in blocks.items():
        found = [LIMIT.match(line) for line in lines]
        limits = [match for match in found if match]
        assert len(limits) == 1, name
        assert limits[0].group(1) == "MEM_" + name.upper().replace("-", "_")


def test_a_machine_profile_names_only_limits_that_exist() -> None:
    known = {
        m.group(1) for lines in services().values() for line in lines if (m := LIMIT.match(line))
    }
    profiles = sorted((DEPLOY / "machines").glob("*.env"))
    assert {path.stem for path in profiles} >= {"cpu", "nvidia", "light"}
    for path in profiles:
        for line in path.read_text(encoding="utf-8").splitlines():
            if line.startswith("MEM_"):
                assert line.split("=", 1)[0] in known, (path.name, line)


def test_the_light_profile_switches_off_vision_and_the_local_model() -> None:
    light = (DEPLOY / "machines" / "light.env").read_text(encoding="utf-8").splitlines()
    assert "HOMEDECK_VISION=off" in light
    assert "HOMEDECK_LOCAL_MODEL=off" in light
    assert not any("local-llm" in line for line in light if line.startswith("COMPOSE_PROFILES"))
