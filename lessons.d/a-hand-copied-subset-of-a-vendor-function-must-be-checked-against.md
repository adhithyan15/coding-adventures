---
category: Native extensions & FFI
---

# A hand-copied subset of a vendor function must be checked against every caller, not the ones in use when it was copied

The Uno R4 WiFi bridge replaces the Arduino core's `getPinCfgs` with its own,
and its matcher handled PWM, ADC and DAC. Wire was added later and asks for
SCL and SDA: the matcher answered false, `TwoWire::begin` configured nothing,
and every I2C call failed. Every test compiled and passed, because the fakes
model the bridge's entry points, not what the Arduino code asks of it.

When replacing a library function, handle every request its linked callers can
make (search them), or make an unhandled one fail loudly. A feature that no
board has run is not known to work, whatever the fakes say.
