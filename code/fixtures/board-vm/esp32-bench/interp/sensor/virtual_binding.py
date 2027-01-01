"""Offline smoke test of the sealed bvmbench binding. No real clock or bus."""
import bvmbench


class VirtualI2C:
    def __init__(self):
        self.pointer = 0
        self.power = 0

    def writeto(self, address, data, stop):
        if address != 118 or not stop:
            raise ValueError("bad address or missing STOP")
        self.pointer = data[0]
        if len(data) == 2 and self.pointer == 27:
            self.power = data[1]
        return len(data)

    def readfrom(self, address, n, stop):
        if address != 118 or not stop or n != 1:
            raise ValueError("bad read")
        if self.pointer == 3 and self.power != 19:
            raise ValueError("conversion not triggered")
        return [REGISTERS[self.pointer]]

    def deinit(self):
        self.power = 0


def workload():
    return sensor_loop(bvmbench)


bvmbench.sensor_attach(MachineBus(VirtualI2C, lambda: None))
bvmbench.serve(workload, "sensor_loop", "bytecode")
bvmbench.sensor_attach(None)
