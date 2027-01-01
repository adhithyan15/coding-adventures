"""BMP388 sensor_loop for MicroPython. A bus supplies the fixture effect hooks."""


def sensor_loop(bus):
    # The hardware adapter raises on errors. The finally block releases the bus.
    bus.open()
    try:
        def rd(reg):
            bus.write(0x76, 1, reg)
            return bus.read_u8(0x76)

        if rd(0) != 0x50:
            return 0
        bus.write(0x76, 2, 0x1b00)
        bus.write(0x76, 2, 0x1c00)
        bus.write(0x76, 2, 0x1b13)
        bus.sleep_ms(10)
        if (rd(3) & 96) != 96:
            return 0

        def word(reg):
            return rd(reg) + (rd(reg + 1) << 8)

        def signed(reg):
            return (rd(reg) ^ 128) - 128

        def signed_word(reg):
            return (word(reg) ^ 32768) - 32768

        raw = word(4) | (rd(6) << 16)
        dt = (word(7) | (rd(9) << 16)) - (word(49) << 8)
        slope = word(51)
        if slope == 0 or slope == 65535:
            return 0
        t = ((dt >> 12) * slope >> 6) + ((dt & 4095) * slope >> 18)
        t += (((dt >> 9) * (dt >> 9) >> 8) * signed(53)) >> 10
        t = (t + 8) >> 4
        if t < -10240 or t > 21760:
            return 0
        square = t * t >> 12
        cube = (square >> 2) * t >> 10
        sens = (signed_word(54) - 16384) << 8
        sens += (signed_word(56) - 16384) * t >> 9
        sens += signed(58) * square >> 8
        sens += signed(59) * cube >> 9
        p = word(60) << 7
        p += word(62) * t >> 10
        p += signed(64) * square >> 8
        p += signed(65) * cube >> 11
        p += (sens >> 12) * (raw >> 12)
        p += ((sens >> 12) * (raw & 4095) + (sens & 4095) * (raw >> 12)) >> 12
        curve = signed_word(66)
        curve += signed(68) * t >> 8
        curve += signed(69) * raw >> 17
        p += ((raw >> 9) * (raw >> 9) >> 15) * curve >> 11
        p = (p + 8) >> 4
        if p < 30000 or p > 125000:
            return 0
        return (p << 14) | (4000 + ((t * 100 + 128) >> 8))
    finally:
        bus.close()


class MachineBus:
    """Pass a factory for the selected board's physical machine.I2C bus."""

    def __init__(self, factory, release):
        self.factory = factory
        self.release = release

    def open(self):
        try:
            self.bus = self.factory()
        except Exception:
            self.release()
            raise

    def write(self, addr, length, value):
        data = bytes([value] if length == 1 else [value >> 8, value & 255])
        if self.bus.writeto(addr, data, True) != length:
            raise OSError("I2C NACK")

    def read_u8(self, addr):
        return self.bus.readfrom(addr, 1, True)[0]

    def sleep_ms(self, ms):
        import time
        time.sleep_ms(ms)

    def close(self):
        try:
            self.bus.deinit()
        finally:
            # Port-specific deinit may be empty. Explicitly release both pins.
            self.release()
