"""The BVM20 benchmark programs, written in Python.

They mirror ``code/fixtures/board-vm/esp32-bench/host/src/workloads.rs``
instruction for instruction; ``experiments/check_workloads.py`` proves the
modules are the same bytes.  GPIO2 is an output (the ESP32 DevKit's LED);
GPIO4 is an input with the pull-up and nothing attached, so it reads HIGH.
"""

from __future__ import annotations

from .program import Program

LED = 2
INPUT = 4
MIX_SEED = 0x1234_5678
MIX_MULTIPLIER = 1_664_525
MIX_INCREMENT = 1_013_904_223
MIX_SHIFT = 13
MIX_ITERATIONS = 256
TOGGLE_WRITES = 500
PULSES = 5


def mix() -> Program:
    """256 turns of a 32-bit generator that reads the input each turn and
    drives the LED with its top bit.  Returns the final state."""
    p = Program(max_stack=4)
    led = p.gpio_open(LED, "output")
    button = p.gpio_open(INPUT, "input_pullup")
    state = p.var(MIX_SEED, width="u32")
    with p.repeat(MIX_ITERATIONS):
        p.set(state, state * MIX_MULTIPLIER + MIX_INCREMENT + p.read(button).to_u32())
        p.set(state, state ^ (state >> MIX_SHIFT))
        p.write(led, (state >> 31).nonzero())
    p.write(led, False)
    p.close(led)
    p.close(button)
    p.return_value(state)
    return p


def toggle(writes: int = TOGGLE_WRITES) -> Program:
    """Write the LED ``writes`` times, HIGH when the down-counter is even."""
    p = Program()
    led = p.gpio_open(LED, "output")
    with p.repeat(writes) as remaining:
        p.write(led, (remaining & 1) == 0)
    p.close(led)
    return p.finish()


def pulse() -> Program:
    """Five 100 ms on, 200 ms off flashes."""
    p = Program()
    led = p.gpio_open(LED, "output")
    with p.repeat(PULSES, counter="u8"):
        p.write(led, True)
        p.sleep_ms(100)
        p.write(led, False)
        p.sleep_ms(200)
    p.close(led)
    return p.finish()


def edit_count(edit: int) -> int:
    """Writes made by the program of iteration-latency edit ``edit``."""
    return 10 + 2 * edit
