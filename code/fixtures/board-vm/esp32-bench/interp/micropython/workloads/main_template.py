# BVM21: the board's main.py. The host fills in WORKLOAD, VARIANT and FREQ
# and uploads it with the workload's module; on every boot MicroPython runs
# it, and serve() hands the console to the bench core until the host sends
# #X.
#
# FREQ is the CPU clock the board's BVM20 firmware runs at (240 MHz on the
# ESP32, whose MicroPython build defaults to 160 MHz), so every contender is
# measured at the same clock. The boot chunk reports the clock in force.
import machine

if machine.freq() != FREQ:  # noqa: F821  (FREQ is filled in by the host)
    machine.freq(FREQ)  # noqa: F821

import bvmbench
import WORKLOAD as module

bvmbench.serve(module.workload_VARIANT, "WORKLOAD", "VARIANT")
