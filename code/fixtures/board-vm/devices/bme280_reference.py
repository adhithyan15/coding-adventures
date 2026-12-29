"""Reference arithmetic for the BME280 channels (BVM26 section 10).

The idea
========

A BME280 does not report degrees.  It reports three raw counts and, once, a
block of *calibration* numbers measured at the factory.  The data sheet gives
integer formulas that turn the counts into temperature, pressure and humidity.
Every language package must get the same integers out, so this file is the
formulas written once, as plainly as possible, to produce shared test vectors
(``bme280_vectors.json``).

It is a reference, not the driver.  The driver is Rust (``board-vm-drivers``);
this is what it is compared with.

Wide arithmetic, narrow checks
==============================

The data sheet's code is C with 32-bit variables.  With calibration numbers a
real part can have, nothing overflows.  With numbers it cannot have (a blank or
corrupted block), C would overflow: for signed values that is undefined, and
for unsigned ones it silently wraps to a plausible-looking pressure.

So BVM26 says: compute **exactly** (64 bits is always enough; Python integers
are wider still), and after every step check that the value fits the type the
data sheet's code gives it.  A value that does not fit is an error, never a
wrapped number.  Think of a calculator that shows "E" instead of dropping the
digits that did not fit on the display.

Which error, and when
=====================

A driver meets the calibration once, at ``open``, and the raw counts at every
``read``.  The two get different errors, because the user does different
things about them:

* ``calibration`` is raised only by the check ``open`` makes
  (``check_calibration``): a value its register cannot hold, a blank block
  (all 0x00 or all 0xFF), or a ``dig_P1`` of zero, with which no pressure can
  ever be computed.  Nothing will cure it; the part or the wiring is wrong.
* A step that does not fit during a ``read`` is ``reading_out_of_range``,
  the same kind as a result outside the part's range.  The calibration
  already passed, so what failed is this reading, and a second read may
  succeed (BVM26 retries the kind).

``>>`` below is Python's: it floors, for negative numbers too, which is the
arithmetic shift the data sheet assumes.

This module has no I/O.  ``compensate`` takes numbers and returns numbers.
"""

from __future__ import annotations

from collections.abc import Mapping

S32_MIN, S32_MAX = -(2**31), 2**31 - 1
U32_MAX = 2**32 - 1

# The raw counts that mean "this measurement was skipped" (data sheet 5.4.7,
# 5.4.8, 5.4.9): 0x80000 for the two 20-bit values, 0x8000 for humidity.
SKIPPED_20, SKIPPED_16 = 0x80000, 0x8000

# The part's operating range, in the channels' integers (section 10).
TEMPERATURE = (-4000, 8500)  # 0.01 degC
PRESSURE = (30000, 110000)  # Pa

# Calibration names and the (min, max) each can hold as read from the part.
CALIBRATION = {
    "dig_T1": (0, 65535), "dig_T2": (-32768, 32767), "dig_T3": (-32768, 32767),
    "dig_P1": (0, 65535), "dig_P2": (-32768, 32767), "dig_P3": (-32768, 32767),
    "dig_P4": (-32768, 32767), "dig_P5": (-32768, 32767),
    "dig_P6": (-32768, 32767), "dig_P7": (-32768, 32767),
    "dig_P8": (-32768, 32767), "dig_P9": (-32768, 32767),
    "dig_H1": (0, 255), "dig_H2": (-32768, 32767), "dig_H3": (0, 255),
    "dig_H4": (-2048, 2047), "dig_H5": (-2048, 2047), "dig_H6": (-128, 127),
}  # fmt: skip


class DeviceError(Exception):
    """A typed failure; ``kind`` is a BVM26 error kind."""

    def __init__(self, kind: str, why: str) -> None:
        super().__init__(f"{kind}: {why}")
        self.kind = kind


# What a block of bytes that are all 0xFF decodes to: the unsigned values at
# their maximum and every signed one at -1.  All 0x00 decodes to all zeros.
UNSIGNED = {"dig_T1", "dig_P1", "dig_H1", "dig_H3"}


def check_calibration(cal: Mapping[str, int]) -> None:
    """The check ``open`` makes; the only source of ``calibration``."""
    for name, (low, high) in CALIBRATION.items():
        if not low <= cal[name] <= high:
            raise DeviceError("calibration", f"{name} cannot hold {cal[name]}")
    if all(cal[name] == 0 for name in CALIBRATION):
        raise DeviceError("calibration", "the block is blank: every byte is 0x00")
    if all(
        cal[name] == (high if name in UNSIGNED else -1)
        for name, (_, high) in CALIBRATION.items()
    ):
        raise DeviceError("calibration", "the block is blank: every byte is 0xFF")
    if cal["dig_P1"] == 0:
        raise DeviceError("calibration", "dig_P1 is 0: the pressure divisor is zero")


def s32(value: int) -> int:
    """``value`` if it fits a signed 32-bit word, else ``reading_out_of_range``."""
    if not S32_MIN <= value <= S32_MAX:
        raise DeviceError(
            "reading_out_of_range", f"{value} does not fit a signed 32-bit word"
        )
    return value


def u32(value: int) -> int:
    """``value`` if it fits 32 unsigned bits, else ``reading_out_of_range``."""
    if not 0 <= value <= U32_MAX:
        raise DeviceError(
            "reading_out_of_range", f"{value} does not fit 32 unsigned bits"
        )
    return value


def fine_temperature(cal: Mapping[str, int], adc_t: int) -> int:
    """``t_fine``: the temperature term all three formulas share."""
    t1, t2, t3 = cal["dig_T1"], cal["dig_T2"], cal["dig_T3"]
    var1 = s32(s32(((adc_t >> 3) - (t1 << 1)) * t2) >> 11)
    delta = (adc_t >> 4) - t1
    var2 = s32(s32((s32(delta * delta) >> 12) * t3) >> 14)
    return s32(var1 + var2)


def temperature(t_fine: int) -> int:
    """Hundredths of a degree Celsius: the data sheet's ``T``."""
    return s32(t_fine * 5 + 128) >> 8


def pressure(cal: Mapping[str, int], t_fine: int, adc_p: int) -> int:
    """Pascals: the data sheet's 32-bit form, with its unsigned steps exact.

    In the C code ``p`` is unsigned.  Three steps there can wrap silently: the
    subtraction that starts it, the multiplication by 3125, and the cast of
    the divisor.  Here each must hold as written, or the answer is
    ``reading_out_of_range``.
    """
    var1 = s32((t_fine >> 1) - 64000)
    quarter = s32((var1 >> 2) * (var1 >> 2))
    var2 = s32((quarter >> 11) * cal["dig_P6"])
    var2 = s32(var2 + s32(s32(var1 * cal["dig_P5"]) << 1))
    var2 = s32((var2 >> 2) + (cal["dig_P4"] << 16))
    var1 = (
        s32(
            (s32(cal["dig_P3"] * (quarter >> 13)) >> 3)
            + (s32(cal["dig_P2"] * var1) >> 1)
        )
        >> 18
    )
    var1 = s32((32768 + var1) * cal["dig_P1"]) >> 15
    if var1 <= 0:
        # Zero is the data sheet's own "avoid division by zero" case.  A
        # dig_P1 of 0 always reaches it, which is why ``open`` refuses that
        # value; a dig_P1 of 1 reaches it for some temperatures.  A negative
        # divisor would be cast to a huge unsigned one in C; no input reaches
        # that, since 32768 + var1 is at least 24576 here, and the check
        # costs nothing.
        raise DeviceError("reading_out_of_range", f"pressure divisor is {var1}")
    p = u32((1048576 - adc_p) - (var2 >> 12))  # unsigned subtraction
    p = u32(p * 3125)  # unsigned multiplication
    # The data sheet keeps one more bit of precision when there is room.
    p = u32((p << 1) // var1) if p < 2**31 else u32((p // var1) * 2)
    eighth = u32((p >> 3) * (p >> 3))
    var1 = s32(cal["dig_P9"] * s32(eighth >> 13)) >> 12
    var2 = s32((p >> 2) * cal["dig_P8"]) >> 13
    return u32(s32(p) + (s32(var1 + var2 + cal["dig_P7"]) >> 4))


def humidity_q10(cal: Mapping[str, int], t_fine: int, adc_h: int) -> int:
    """Percent relative humidity times 1024: the data sheet's Q22.10 ``H``.

    The last two steps clamp to 0..100 %RH; that clamp is the data sheet's.
    """
    v = s32(t_fine - 76800)
    left = (
        s32(
            s32(s32((adc_h << 14) - (cal["dig_H4"] << 20)) - s32(cal["dig_H5"] * v))
            + 16384
        )
        >> 15
    )
    inner = s32(
        (s32(v * cal["dig_H6"]) >> 10) * s32((s32(v * cal["dig_H3"]) >> 11) + 32768)
    )
    right = s32(s32(s32((inner >> 10) + 2097152) * cal["dig_H2"]) + 8192) >> 14
    v = s32(left * right)
    v = s32(v - (s32(s32(s32((v >> 15) * (v >> 15)) >> 7) * cal["dig_H1"]) >> 4))
    v = min(max(v, 0), 419430400)
    return v >> 12


def compensate(
    cal: Mapping[str, int], adc_t: int, adc_p: int, adc_h: int
) -> dict[str, int]:
    """The three channel integers, or a ``DeviceError``.

    Order matters and is part of the contract: the calibration check that
    ``open`` makes (``calibration``); skipped measurements (``not_ready``);
    then temperature, pressure, humidity in that order, because the other two
    need the temperature.  For each, its arithmetic and then its range are
    both ``reading_out_of_range``.
    """
    check_calibration(cal)
    if adc_t == SKIPPED_20 or adc_p == SKIPPED_20 or adc_h == SKIPPED_16:
        raise DeviceError("not_ready", "the part reports no measurement")
    t_fine = fine_temperature(cal, adc_t)
    out: dict[str, int] = {}
    for name, value, (low, high) in (
        ("temperature", lambda: temperature(t_fine), TEMPERATURE),
        ("pressure", lambda: pressure(cal, t_fine, adc_p), PRESSURE),
    ):
        out[name] = value()
        if not low <= out[name] <= high:
            raise DeviceError("reading_out_of_range", f"{name} is {out[name]}")
    # floor(H * 1000 / 1024): thousandths of a percent.  H is at most 102400.
    out["humidity"] = humidity_q10(cal, t_fine, adc_h) * 1000 // 1024
    return out
