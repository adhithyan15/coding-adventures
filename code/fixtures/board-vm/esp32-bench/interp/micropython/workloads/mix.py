# BVM21 mix: 256 rounds of read pin 4, update a 32-bit linear congruential
# state with the level, write its top bit to pin 2; return the state.
# Mirrors handwritten/mix.c. Python integers do not wrap, so the bytecode
# and native variants mask to 32 bits (& 0xFFFFFFFF), which on a 32-bit
# MicroPython also means the state leaves the small-int range and is a
# heap-allocated big integer: that cost is part of what idiomatic Python
# pays here. Viper's uint wraps at 32 bits by itself.
import micropython
from bvmbench import gpio_close, gpio_open, gpio_read, gpio_write

MASK = 0xFFFFFFFF


def workload_bytecode():
    gpio_open(2, 1)
    gpio_open(4, 2)
    state = 0x12345678
    for _ in range(256):
        level = gpio_read(4)
        state = (state * 1664525 + 1013904223 + level) & MASK
        state ^= state >> 13
        gpio_write(2, state >> 31)
    gpio_write(2, 0)
    gpio_close(2)
    gpio_close(4)
    return state


@micropython.native
def workload_native():
    gpio_open(2, 1)
    gpio_open(4, 2)
    state = 0x12345678
    for _ in range(256):
        level = gpio_read(4)
        state = (state * 1664525 + 1013904223 + level) & MASK
        state ^= state >> 13
        gpio_write(2, state >> 31)
    gpio_write(2, 0)
    gpio_close(2)
    gpio_close(4)
    return state


@micropython.viper
def workload_viper() -> uint:  # noqa: F821  (viper's uint)
    gpio_open(2, 1)
    gpio_open(4, 2)
    state = uint(0x12345678)  # noqa: F821  (viper's uint)
    i: int = 0
    while i < 256:
        level = uint(int(gpio_read(4)))  # noqa: F821  (viper's uint)
        state = state * uint(1664525) + uint(1013904223) + level  # noqa: F821  (viper's uint)
        state ^= state >> 13
        gpio_write(2, int(state >> 31))
        i += 1
    gpio_write(2, 0)
    gpio_close(2)
    gpio_close(4)
    return state
