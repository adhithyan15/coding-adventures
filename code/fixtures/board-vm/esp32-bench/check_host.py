"""Simulated fidelity check, run before anything is flashed.

For every workload, three traces must equal the oracle (oracle.py):
  * the Rust VM with a recording HAL (bvm-bench emit writes <wl>.vmtrace),
  * the ejected C compiled for the host (cc, linked with host_check.c),
  * the hand-written C compiled the same way.

Usage: python3 check_host.py <emit-dir>
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import oracle

HERE = Path(__file__).resolve().parent


def parse(text: str):
    lines = text.strip().splitlines()
    head = next(line for line in lines if line.startswith("return"))
    events = [tuple(int(x) for x in line.split()) for line in lines if not line.startswith("return")]
    fields = dict(f.split("=") for f in head.split()[1:])
    return events, (int(fields["kind"]), int(fields["value"]))


def native_trace(source: Path, emit: Path, workdir: Path) -> str:
    exe = workdir / (source.stem + "-" + source.parent.name)
    subprocess.run(
        ["cc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-I", str(emit),
         str(HERE / "host_check.c"), str(source), "-o", str(exe)],
        check=True,
    )
    return subprocess.run([str(exe)], check=True, capture_output=True, text=True).stdout


def main() -> int:
    emit = Path(sys.argv[1]).resolve()
    failures = 0
    for name in oracle.WORKLOADS:
        want = oracle.expected(name)
        sources = {
            "vm": (emit / f"{name}.vmtrace").read_text(),
            "ejected": native_trace(emit / f"{name}.c", emit, emit),
            "handwritten": native_trace(HERE / "handwritten" / f"{name}.c", emit, emit),
        }
        for label, text in sources.items():
            got = parse(text)
            ok = got == (want[0], want[1])
            failures += not ok
            print(f"{name:7} {label:11} events={len(got[0]):5} return={got[1]} "
                  f"{'MATCH' if ok else 'MISMATCH'}")
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
