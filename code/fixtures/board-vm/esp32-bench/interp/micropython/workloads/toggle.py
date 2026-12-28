# BVM21 toggle: open pin 2 as an output, write it 500 times, alternating,
# close it. Mirrors handwritten/toggle.c: write n = 500..1, high when n is
# even. Three variants of one body: MicroPython bytecode, the native
# emitter, and viper (machine integers, no Python integer semantics).
import micropython
from bvmbench import gpio_close, gpio_open, gpio_write


def workload_bytecode():
    gpio_open(2, 1)
    for n in range(500, 0, -1):
        gpio_write(2, n % 2 == 0)
    gpio_close(2)


@micropython.native
def workload_native():
    gpio_open(2, 1)
    for n in range(500, 0, -1):
        gpio_write(2, n % 2 == 0)
    gpio_close(2)


@micropython.viper
def workload_viper():
    gpio_open(2, 1)
    n: int = 500
    while n:
        gpio_write(2, (n & 1) == 0)
        n -= 1
    gpio_close(2)
