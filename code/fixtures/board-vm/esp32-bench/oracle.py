"""Independent model of the BVM20 workloads.

This file states what each workload must do, in plain Python, without
importing or reading any Board VM code or module bytes. Every run, in every
deployment mode, must produce exactly this effect sequence and return value.

An effect is (kind, pin, arg), numbered as in sketch/bvm_bench/bench_hooks.cpp:

    1 open   (pin, mode)     mode 1 = OUTPUT, 2 = INPUT_PULLUP
    2 write  (pin, level)
    3 read   (pin, level)    GPIO4 has a pull-up and nothing attached: 1
    4 close  (pin, 0)
    5 sleep  (0, milliseconds)

A return is (kind, value): kind 0 = nothing, 4 = u32.
"""

from __future__ import annotations

import json
import sys

MASK = 0xFFFF_FFFF
LED, INPUT = 2, 4
OPEN, WRITE, READ, CLOSE, SLEEP = 1, 2, 3, 4, 5


def mix():
    events = [(OPEN, LED, 1), (OPEN, INPUT, 2)]
    state = 0x1234_5678
    for _ in range(256):
        level = 1  # pull-up, nothing attached
        events.append((READ, INPUT, level))
        state = (state * 1_664_525 + 1_013_904_223 + level) & MASK
        state ^= state >> 13
        events.append((WRITE, LED, state >> 31))
    events += [(WRITE, LED, 0), (CLOSE, LED, 0), (CLOSE, INPUT, 0)]
    return events, (4, state)


def toggle(count=1000):
    events = [(OPEN, LED, 1)]
    for n in range(count, 0, -1):
        events.append((WRITE, LED, 1 if n % 2 == 0 else 0))
    events.append((CLOSE, LED, 0))
    return events, (0, 0)


def pulse():
    events = [(OPEN, LED, 1)]
    for _ in range(5):
        events += [(WRITE, LED, 1), (SLEEP, 0, 100), (WRITE, LED, 0), (SLEEP, 0, 200)]
    events.append((CLOSE, LED, 0))
    return events, (0, 0)


WORKLOADS = {"mix": mix, "toggle": toggle, "pulse": pulse}


def expected(name):
    if name.startswith("edit"):
        return toggle(10 + 2 * int(name[4:]))
    return WORKLOADS[name]()


if __name__ == "__main__":
    for name in sys.argv[1:] or WORKLOADS:
        events, ret = expected(name)
        print(json.dumps({"workload": name, "events": len(events), "return": ret}))
