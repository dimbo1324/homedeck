"""What the machine this service runs on can do (`machine.rs`): processor threads, memory, an
NVIDIA card, a local model. HomeDeck Server runs on a laptop with an RTX 3050 and on a PC
without any NVIDIA card alike (Q71); a worker sizes its work from this, and every value can be
set by hand when detection is wrong.

| Variable | Meaning | Default |
|---|---|---|
| `HOMEDECK_CPUS` | threads the service may use | what the container is given |
| `HOMEDECK_MEMORY_MB` | memory the service may use | the container's limit, else the machine's |
| `HOMEDECK_GPU` | `auto`, `none`, or `<name>:<MB>` | `auto`: asks `nvidia-smi` |
| `HOMEDECK_LOCAL_MODEL` | `on` when Ollama runs beside the services | `off` |
"""

import os
import subprocess
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from functools import cache
from pathlib import Path
from typing import Final

NVIDIA_SMI_TIMEOUT: Final = 5.0
_CGROUP_MEMORY: Final = Path("/sys/fs/cgroup/memory.max")
_MEMINFO: Final = Path("/proc/meminfo")


@dataclass(frozen=True, slots=True)
class Gpu:
    name: str
    memory_mb: int


@dataclass(frozen=True, slots=True)
class Probes:
    """What the machine itself says; replaced in tests."""

    cpus: Callable[[], int]
    memory_mb: Callable[[], int | None]
    gpu: Callable[[], Gpu | None]


@dataclass(frozen=True, slots=True)
class Machine:
    cpus: int
    memory_mb: int | None
    gpu: Gpu | None
    #: A local model is served (Ollama behind LiteLLM's `local-small` and `smart-local`).
    #: Without one, a `local_only` chat is never given to a model at all.
    local_model: bool

    @classmethod
    def detect(
        cls, environ: Mapping[str, str] | None = None, probes: Probes | None = None
    ) -> "Machine":
        env = os.environ if environ is None else environ
        probe = probes or system_probes()

        def declared(name: str) -> str | None:
            return env.get(name, "").strip() or None

        cpus_text = declared("HOMEDECK_CPUS")
        cpus = int(cpus_text) if cpus_text and cpus_text.isdigit() and int(cpus_text) > 0 else None
        memory_text = declared("HOMEDECK_MEMORY_MB")
        memory = int(memory_text) if memory_text and memory_text.isdigit() else None
        gpu_text = declared("HOMEDECK_GPU")
        if gpu_text is None or gpu_text == "auto":
            gpu = probe.gpu()
        elif gpu_text == "none":
            gpu = None
        else:
            gpu = parse_gpu(gpu_text)
        return cls(
            cpus=cpus if cpus is not None else probe.cpus(),
            memory_mb=memory if memory is not None else probe.memory_mb(),
            gpu=gpu,
            local_model=declared("HOMEDECK_LOCAL_MODEL") == "on",
        )

    def worker_threads(self, keep: int) -> int:
        """Threads for a CPU-heavy worker, leaving `keep` for everything else on the machine."""
        return max(self.cpus - keep, 1)

    @property
    def gpu_memory_mb(self) -> int:
        """The card's memory, 0 without a card."""
        return 0 if self.gpu is None else self.gpu.memory_mb


def parse_gpu(line: str) -> Gpu | None:
    """`<name>,<MB>` as `nvidia-smi --format=csv,noheader,nounits` prints it, or `<name>:<MB>`."""
    cut = max(line.rfind(":"), line.rfind(","))
    if cut < 0:
        return None
    name, memory = line[:cut].strip(), line[cut + 1 :].strip()
    if not name or not memory.isdigit() or int(memory) <= 0:
        return None
    return Gpu(name, int(memory))


def _cpus() -> int:
    affinity = getattr(os, "sched_getaffinity", None)
    count = len(affinity(0)) if affinity is not None else os.cpu_count()
    return max(count or 1, 1)


def _memory_mb() -> int | None:
    """The container's limit (cgroup v2), else the machine's memory (Linux); unknown elsewhere."""
    try:
        limit = _CGROUP_MEMORY.read_text(encoding="ascii").strip()
        if limit.isdigit():
            return int(limit) // (1024 * 1024)
    except OSError:
        pass
    try:
        for line in _MEMINFO.read_text(encoding="ascii").splitlines():
            if line.startswith("MemTotal:"):
                return int(line.split()[1]) // 1024
    except (OSError, ValueError, IndexError):
        return None
    return None


def _nvidia_smi() -> Gpu | None:
    """The first NVIDIA card. In a container `nvidia-smi` is there only when the card was given
    to it, which is exactly when the card can be used."""
    try:
        done = subprocess.run(
            ["nvidia-smi", "--query-gpu=name,memory.total", "--format=csv,noheader,nounits"],  # noqa: S607
            capture_output=True,
            text=True,
            timeout=NVIDIA_SMI_TIMEOUT,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    if done.returncode != 0:
        return None
    for line in done.stdout.splitlines():
        found = parse_gpu(line)
        if found is not None:
            return found
    return None


def system_probes() -> Probes:
    return Probes(cpus=_cpus, memory_mb=_memory_mb, gpu=_nvidia_smi)


@cache
def current() -> Machine:
    """This machine, detected once."""
    return Machine.detect()
