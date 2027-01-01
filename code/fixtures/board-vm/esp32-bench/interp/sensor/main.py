"""MicroPython startup with the sensor-enabled bvmbench module."""
import sys
import machine
import bvmbench
from sensor_loop import MachineBus, sensor_loop

# Match the sensor-only fixture's I2C controller and physical pins.
if sys.platform == "esp32":
    sda, scl, hz = 21, 22, 240000000
elif sys.platform == "rp2":
    sda, scl, hz = 0, 1, 125000000
else:
    raise RuntimeError("sensor_loop requires ESP32_GENERIC or RPI_PICO")

if machine.freq() != hz:
    machine.freq(hz)


def release():
    machine.Pin(scl, machine.Pin.IN, None)
    machine.Pin(sda, machine.Pin.IN, None)


def create():
    return machine.I2C(0, sda=machine.Pin(sda), scl=machine.Pin(scl),
                       freq=100000, timeout=25000)


def workload():
    return sensor_loop(bvmbench)


bvmbench.sensor_attach(MachineBus(create, release))
try:
    bvmbench.serve(workload, "sensor_loop", "bytecode")
finally:
    bvmbench.sensor_attach(None)
