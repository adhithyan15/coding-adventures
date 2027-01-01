"""Test data: the collect files a board that refuses a control would give.

Used by the sweeps' and the comparator's tests, so their fake boards speak
the bench protocol: sealed chunks, one trace per trial, built from the
oracle. Nothing here is used to judge a run.
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

HERE = Path(__file__).resolve().parent


def _load(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


controls = _load("controls", HERE / "controls.py")
analyze = _load("analyze", HERE.parent / "analyze.py")
oracle = controls.oracle


def sealed(body: str) -> str:
    return body + f"#SUM {analyze.fnv1a(body.encode('latin-1'))}\n"


def outcome(control: str) -> tuple[int, int, int, list]:
    """(status, kind, value, effects) of one trial of a refused control."""
    events, ret = oracle.expected(controls.CONTROL_WORKLOAD)
    if control == "mix255":
        events, ret = oracle.mix(oracle.MIX_ITERATIONS - 1)
        return 0, ret[0], ret[1], events
    return controls.RESULT_REFUSED, 0, 0, events


def control_collect(control: str, board: str, mode: str, trials: int, boot: str) -> str:
    """The text of a control's collect file. `boot` is the boot line."""
    status, kind, value, events = outcome(control)
    out = [
        f"#HOSTMETA board={board} mode={mode} wl=mix trials={trials}\n",
        sealed(boot.rstrip("\n") + "\n"),
    ]
    for t in range(trials):
        header = (
            f"#BVMTRACE board={board} mode={mode} wl=mix trial={t} "
            f"status={status} kind={kind} value={value} insns=0 call=100000 "
            f"n={len(events)} overflow=0\n"
        )
        lines = [header]
        clock = 1000
        for k, pin, arg in events:
            lines.append(f"{k} {pin} {arg} {clock} {clock + 10}\n")
            clock += 100
        out.append(sealed("".join(lines)))
    return "".join(out)
