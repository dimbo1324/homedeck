import pytest
from common_helpers import CLOUD_ONLY, WITH_LOCAL

from homedeck_common.machine import Machine
from homedeck_enricher.sizing import BATCH_BY_MEMORY, BATCH_WITHOUT_MEMORY, batch_for, choose


def machine(cpus: int = 8, memory: int | None = 16_000) -> Machine:
    return Machine(cpus=cpus, memory_mb=memory, gpu=None, local_model=False)


@pytest.mark.parametrize(
    ("memory", "batch"),
    [
        (64_000, 64),
        (12_000, 64),
        (11_999, 32),
        (6_000, 32),
        (5_999, 16),
        (3_000, 16),
        (2_999, 8),
        (0, 8),
        (None, BATCH_WITHOUT_MEMORY),
    ],
)
def test_the_batch_follows_the_memory(memory: int | None, batch: int) -> None:
    assert batch_for(memory) == batch


def test_the_table_is_ordered_from_the_most_memory_down() -> None:
    floors = [floor for floor, _ in BATCH_BY_MEMORY]
    assert floors == sorted(floors, reverse=True)
    assert floors[-1] == 0


@pytest.mark.parametrize(("cpus", "threads"), [(16, 14), (4, 2), (2, 1), (1, 1)])
def test_two_threads_are_left_to_the_rest_of_the_machine(cpus: int, threads: int) -> None:
    assert choose(machine(cpus=cpus), {}).threads == threads


def test_the_machines_of_the_owner() -> None:
    assert choose(WITH_LOCAL, {}).batch_items == 64
    assert choose(CLOUD_ONLY, {}).batch_items == 32


def test_the_environment_overrides_both() -> None:
    sizing = choose(machine(), {"HOMEDECK_EMBED_THREADS": "3", "HOMEDECK_EMBED_BATCH": "5"})
    assert (sizing.threads, sizing.batch_items) == (3, 5)


@pytest.mark.parametrize("value", ["", "x", "0", "-2", " "])
def test_a_bad_override_is_ignored(value: str) -> None:
    sizing = choose(
        machine(cpus=8, memory=7_000),
        {"HOMEDECK_EMBED_THREADS": value, "HOMEDECK_EMBED_BATCH": value},
    )
    assert (sizing.threads, sizing.batch_items) == (6, 32)
