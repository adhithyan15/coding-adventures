"""Bounded native subprocess adapter for untrusted candidate rulebooks.

The parent caps captured bytes and wall time; a fresh supervisor applies hard
address-space/CPU limits before exec. The enforcement probe is mandatory. This
keeps broader candidate programs from exhausting the clinician's host simply by
producing many valid proofs. Limit exhaustion never produces an accepted result.
"""
from __future__ import annotations

import os
import selectors
import subprocess
import sys
import time
from dataclasses import asdict, dataclass
from pathlib import Path

import core
from runtime import file_digest, read


@dataclass(frozen=True)
class Budget:
    memory_mib: int = 512
    cpu_seconds: int = 20
    wall_seconds: int = 30
    output_bytes: int = 8 * 1024 * 1024

    def validate(self):
        if (any(type(v) is not int for v in asdict(self).values()) or not 64 <= self.memory_mib <= 4096
                or not 1 <= self.cpu_seconds <= 120 or not 1 <= self.wall_seconds <= 180
                or not 1024 <= self.output_bytes <= 32 * 1024 * 1024):
            raise core.Invalid("invalid native execution budget")


def capture(command: list[str], budget: Budget) -> tuple[int, bytes, bytes]:
    """Only explicit application bindings call this adapter, never model text."""
    budget.validate()
    started = time.monotonic()
    collected = {"stdout": bytearray(), "stderr": bytearray()}
    environment = {"PATH": os.defpath, "LANG": "C", "LC_ALL": "C", "PYTHONDONTWRITEBYTECODE": "1"}
    process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=environment)
    try:
        with selectors.DefaultSelector() as selector:
            for name, stream in (("stdout", process.stdout), ("stderr", process.stderr)):
                selector.register(stream, selectors.EVENT_READ, name)
            while selector.get_map():
                if time.monotonic() - started >= budget.wall_seconds:
                    raise core.Invalid("native wall-time budget reached")
                for key, _ in selector.select(timeout=0.02):
                    chunk = os.read(key.fileobj.fileno(), 65536)
                    if not chunk:
                        selector.unregister(key.fileobj)
                    else:
                        if sum(len(v) for v in collected.values()) + len(chunk) > budget.output_bytes:
                            raise core.Invalid("native output budget reached")
                        collected[key.data].extend(chunk)
        remaining = max(0.01, budget.wall_seconds - (time.monotonic() - started))
        code = process.wait(timeout=remaining)
        return code, bytes(collected["stdout"]), bytes(collected["stderr"])
    except subprocess.TimeoutExpired as error:
        raise core.Invalid("native wall-time budget reached") from error
    finally:
        if process.poll() is None:
            process.kill()
        process.wait()
        process.stdout.close()
        process.stderr.close()


class Runner:
    def __init__(self, native, budget=Budget()):
        budget.validate()
        self.native, self.budget = native, budget
        self.worker = Path(__file__).with_name("limits.py")
        self.worker_sha256 = core.digest(read(self.worker))
        code, _, _ = capture([sys.executable, str(self.worker), "--probe"],
                             Budget(memory_mib=64, cpu_seconds=2, wall_seconds=5, output_bytes=4096))
        if code:
            raise core.Invalid("hard native memory limits are unavailable on this host; refusing candidate execution")

    def call(self, name: str, *arguments: str) -> bytes:
        self.native.check_software()
        if (name not in ("cli", "verify") or core.digest(read(self.worker)) != self.worker_sha256
                or file_digest(self.native.paths[name]) != self.native.identity[name]):
            raise core.Invalid("native/supervisor binding changed")
        command = [sys.executable, str(self.worker), "--memory-mib", str(self.budget.memory_mib),
                   "--cpu-seconds", str(self.budget.cpu_seconds), "--expected-sha256", self.native.identity[name],
                   "--", str(self.native.paths[name]), *arguments]
        code, stdout, stderr = capture(command, self.budget)
        if code:
            raise core.Invalid(f"native execution failed or hit a resource limit (exit {code}; stderr_sha256={core.digest(stderr)})")
        return stdout
