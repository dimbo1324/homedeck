import pytest

from homedeck_common.machine import Gpu, Machine, Probes, parse_gpu

CARD = Gpu("NVIDIA GeForce RTX 3050 Laptop GPU", 4096)


def probes(cpus: int = 8, memory: int | None = 16_000, gpu: Gpu | None = CARD) -> Probes:
    return Probes(cpus=lambda: cpus, memory_mb=lambda: memory, gpu=lambda: gpu)


def detect(env: dict[str, str] | None = None, **kwargs: object) -> Machine:
    return Machine.detect(env or {}, probes(**kwargs))  # pyright: ignore[reportArgumentType]


def test_what_the_machine_says_is_used_when_nothing_is_declared() -> None:
    machine = detect()
    assert (machine.cpus, machine.memory_mb, machine.gpu) == (8, 16_000, CARD)
    assert machine.local_model is False


def test_a_machine_without_a_card() -> None:
    machine = detect(gpu=None)
    assert machine.gpu is None
    assert machine.gpu_memory_mb == 0


def test_the_card_memory() -> None:
    assert detect().gpu_memory_mb == 4096


@pytest.mark.parametrize(
    ("value", "expected"),
    [("none", None), ("auto", CARD), ("RTX 4060:8188", Gpu("RTX 4060", 8188)), ("garbage", None)],
)
def test_the_card_can_be_declared(value: str, expected: Gpu | None) -> None:
    assert detect({"HOMEDECK_GPU": value}).gpu == expected


def test_a_declared_card_is_used_even_without_one_found() -> None:
    assert detect({"HOMEDECK_GPU": "X:2048"}, gpu=None).gpu == Gpu("X", 2048)


@pytest.mark.parametrize(
    ("line", "expected"),
    [
        (
            "NVIDIA GeForce RTX 3050 Laptop GPU, 4096",
            Gpu("NVIDIA GeForce RTX 3050 Laptop GPU", 4096),
        ),
        ("RTX:6144", Gpu("RTX", 6144)),
        ("RTX, 0", None),
        (", 4096", None),
        ("RTX, many", None),
        ("RTX", None),
    ],
)
def test_the_card_line(line: str, expected: Gpu | None) -> None:
    assert parse_gpu(line) == expected


def test_threads_and_memory_can_be_declared() -> None:
    machine = detect({"HOMEDECK_CPUS": "3", "HOMEDECK_MEMORY_MB": "4000"})
    assert (machine.cpus, machine.memory_mb) == (3, 4000)


@pytest.mark.parametrize("value", ["0", "-2", "many", " "])
def test_a_bad_thread_count_is_ignored(value: str) -> None:
    assert detect({"HOMEDECK_CPUS": value}).cpus == 8


def test_an_unknown_memory_stays_unknown() -> None:
    assert detect(memory=None).memory_mb is None
    assert detect({"HOMEDECK_MEMORY_MB": "x"}, memory=None).memory_mb is None


@pytest.mark.parametrize(
    ("value", "expected"), [("on", True), ("off", False), ("", False), ("yes", False)]
)
def test_a_local_model_is_only_what_is_switched_on(value: str, expected: bool) -> None:
    assert detect({"HOMEDECK_LOCAL_MODEL": value}).local_model is expected


@pytest.mark.parametrize(("cpus", "keep", "expected"), [(8, 2, 6), (2, 2, 1), (1, 2, 1), (4, 0, 4)])
def test_worker_threads_leave_some_for_the_machine(cpus: int, keep: int, expected: int) -> None:
    assert detect(cpus=cpus).worker_threads(keep) == expected
