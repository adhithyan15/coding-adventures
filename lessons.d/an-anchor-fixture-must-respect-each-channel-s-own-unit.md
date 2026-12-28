---
category: Testing & coverage
---

# An anchor fixture must respect each channel's own unit

A helper that assigns one synthetic value to both T6 and RH_6 can create an
invalid `SensorRow`: T6 is temperature in degrees Celsius, while RH_6 is
relative humidity in percent. For example, a negative temperature can be
valid for T6 and invalid for RH_6. When testing that excluded channels do not
affect a projection, keep both values inside their own declared ranges and
change them independently when the test needs to identify which channel is
excluded.
