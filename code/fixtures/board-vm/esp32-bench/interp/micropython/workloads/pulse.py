# BVM21 pulse: five pulses on pin 2, 100 ms high and 200 ms low, through the
# bench's sleep hook (as every BVM20 build sleeps). Mirrors
# handwritten/pulse.c. Almost all of its time is the sleeps, so it measures
# what an interpreter adds around a wait.
import micropython
from bvmbench import gpio_close, gpio_open, gpio_write, sleep_ms


def workload_bytecode():
    gpio_open(2, 1)
    for _ in range(5):
        gpio_write(2, 1)
        sleep_ms(100)
        gpio_write(2, 0)
        sleep_ms(200)
    gpio_close(2)


@micropython.native
def workload_native():
    gpio_open(2, 1)
    for _ in range(5):
        gpio_write(2, 1)
        sleep_ms(100)
        gpio_write(2, 0)
        sleep_ms(200)
    gpio_close(2)


@micropython.viper
def workload_viper():
    gpio_open(2, 1)
    i: int = 0
    while i < 5:
        gpio_write(2, 1)
        sleep_ms(100)
        gpio_write(2, 0)
        sleep_ms(200)
        i += 1
    gpio_close(2)
