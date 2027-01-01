"""Unsigned-word BMP388 sensor_loop reference and fixed virtual registers.

All shifts except the explicitly signed ones in the polynomial are logical.
Each intermediate has a signed 32-bit bound. C and BVM1 use unsigned
two's-complement words and synthesize sign extension. See BMP388.md.
"""

TRIM = bytes.fromhex("78 69 44 48 fd 6c ee f8 2a 03 f8 00 7d fc 53 fc fb b0 1d 04 fe")
RAW_P = 8_200_000
RAW_T = 8_350_000


def registers(trim=TRIM, pressure=RAW_P, temperature=RAW_T):
    data = pressure.to_bytes(3, "little") + temperature.to_bytes(3, "little")
    return {0: 0x50, 3: 0x70, **dict(enumerate(data, 4)), **dict(enumerate(trim, 0x31))}


def compensate(rd):
    """Read one completed conversion. The order of rd calls is observable."""
    def u16(r):
        return rd(r) | (rd(r+1) << 8)

    def u24(r):
        return u16(r) | (rd(r+2) << 16)

    def i8(r):
        return (rd(r) ^ 128) - 128

    def i16(r):
        return (u16(r) ^ 32768) - 32768

    raw = u24(4)
    dt = u24(7) - (u16(0x31) << 8)
    slope = u16(0x33)
    if slope == 0 or slope == 65535:
        return 0
    # T in Q8. Split the first product into high and low parts to retain
    # precision without computing a 40-bit product.
    t = (((dt >> 12)*slope) >> 6) + (((dt & 4095)*slope) >> 18)
    t += ((((dt >> 9)*(dt >> 9)) >> 8)*i8(0x35)) >> 10
    t = (t+8) >> 4
    if not -10240 <= t <= 21760:
        return 0
    square = (t*t) >> 12
    cube = ((square >> 2)*t) >> 10
    # Pressure sensitivity in Q8, before division by 2^20.
    sens = (i16(0x36)-16384) << 8
    sens += ((i16(0x38)-16384)*t) >> 9
    sens += (i8(0x3a)*square) >> 8
    sens += (i8(0x3b)*cube) >> 9
    # Offset and pressure in Q4.
    p = u16(0x3c) << 7
    p += (u16(0x3e)*t) >> 10
    p += (i8(0x40)*square) >> 8
    p += (i8(0x41)*cube) >> 11
    p += (sens >> 12)*(raw >> 12)
    p += (((sens >> 12)*(raw & 4095)) + ((sens & 4095)*(raw >> 12))) >> 12
    # Quadratic and cubic corrections.
    curve = i16(0x42)
    curve += (i8(0x44)*t) >> 8
    curve += (i8(0x45)*raw) >> 17
    p += ((((raw >> 9)*(raw >> 9)) >> 15)*curve) >> 11
    p = (p+8) >> 4
    if not 30000 <= p <= 125000:
        return 0
    return (p << 14) | (4000 + ((t*100+128) >> 8))
