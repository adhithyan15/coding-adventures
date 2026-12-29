"""BVM21a: the flashed controls, and what each must show.

The host tests show the checker can refuse. They do not show it can refuse
*this engine on this board*, where the binding, the link and the collection
are different code. So each sweep first flashes control images, collects each
as an ordinary cell, and requires the stated refusal of every trial:

| Control | Image                      | Every trial must be                  |
| ------- | -------------------------- | ------------------------------------ |
| mix255  | mix with 255 iterations    | halted, with exactly the 255-round   |
|         | (every engine)             | effects and result: a mismatch       |
| nomask  | mix without the mask       | refused by the range rule, after all |
|         | (stock Lua)                | of mix's effects                     |
| plus32  | a correct mix returning    | refused by the range rule, after     |
|         | state + 2^32               | exactly the oracle's effects         |

lua32, berry32 and the WebAssembly runtimes have no out-of-range value (their
result is 32 bits wide already), so for them the range rule is tested on the
host only and the board is covered by mix255.

A control proves nothing unless it is exact: the refusal is a particular
trial status (bench_result.h's BENCH_STATUS_RESULT_REFUSED), and the effects
must be the whole of the run that control is, so a board that crashed, ran
another program or ran nothing is not mistaken for one that refused.

A sweep records each control in meta.json, and compare_interp.py judges the
recorded raw file again with this same code.
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

BENCH = Path(__file__).resolve().parents[1]
# core/bench_result.h: BENCH_STATUS_RESULT_REFUSED.
RESULT_REFUSED = 100
CONTROL_WORKLOAD = "mix"

REQUIRED = {
    "micropython": ("mix255", "plus32"),
    "espruino": ("mix255", "plus32"),
    "espruino_o2": ("mix255", "plus32"),
    "wasm3": ("mix255",),
    "wamr_classic": ("mix255",),
    "wamr_fast": ("mix255",),
    "lua": ("mix255", "nomask"),
    "lua32": ("mix255",),
    "berry": ("mix255", "plus32"),
    "berry32": ("mix255",),
    "jerry": ("mix255", "plus32"),
    "atomvm": ("mix255", "plus32"),
}

# How each scripted engine's control is made from the workload it controls:
# (the function's first line, the text that ends it, {control: (old, new)}).
# Each replacement must match exactly once inside that function, so a change
# to the workload cannot leave a control that is silently the workload.
SOURCE_EDITS = {
    "micropython": (
        "def workload_bytecode():\n",
        "\n\n\n",
        {
            "mix255": ("range(256)", "range(255)"),
            "plus32": ("    return state\n", "    return state + 4294967296\n"),
        },
    ),
    "espruino": (
        "function workload() {\n",
        "\n}\n",
        {
            "mix255": ("i < 256", "i < 255"),
            "plus32": (
                "return state >>> 0;",
                "return (state >>> 0) + 4294967296;",
            ),
        },
    ),
}


def _load(name: str, path: Path):
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


oracle = _load("oracle", BENCH / "oracle.py")


def source_control(language: str, control: str, source: str) -> str:
    """The workload `source` with one control's edit made in it."""
    header, end, edits = SOURCE_EDITS[language]
    old, new = edits[control]
    if source.count(header) != 1:
        raise ValueError(f"no single {header.strip()!r} to control")
    start = source.index(header)
    stop = source.find(end, start)
    stop = len(source) if stop < 0 else stop + 1
    body = source[start:stop]
    if body.count(old) != 1:
        raise ValueError(f"{control}: {old!r} is not in the function exactly once")
    return source[:start] + body.replace(old, new) + source[stop:]


def judge(control: str, trials: list[dict], requested: int) -> list[str]:
    """Why a control's trials (analyze.parse_collect's) do not show its
    refusal; empty if every one of them does."""
    if requested < 1 or len(trials) != requested:
        return [f"{control}: {len(trials)} trials arrived, {requested} asked for"]
    full_events, _ = oracle.expected(CONTROL_WORKLOAD)
    short_events, short_ret = oracle.mix(oracle.MIX_ITERATIONS - 1)
    problems = []
    for i, t in enumerate(trials):
        if not t["intact"]:
            problems.append(f"{control}: trial {i} is corrupt")
            continue
        hdr = t.get("host", t["hdr"])
        try:
            status, kind, value = (int(hdr[k]) for k in ("status", "kind", "value"))
        except (KeyError, ValueError):
            problems.append(f"{control}: trial {i} lacks its status or result")
            continue
        events = [e[:3] for e in t["events"] if e[0] != 6]
        if control == "mix255":
            shown = (
                status == 0 and events == short_events and (kind, value) == short_ret
            )
        elif control == "plus32":
            shown = status == RESULT_REFUSED and events == full_events
        elif control == "nomask":
            # The unmasked levels differ, so only the shape of the run is held:
            # every read, write and close happened before the refusal.
            shape = [e[:2] for e in events] == [e[:2] for e in full_events]
            shown = status == RESULT_REFUSED and shape
        else:
            return [f"unknown control {control}"]
        if not shown:
            problems.append(f"{control}: trial {i} did not show its refusal")
    return problems
