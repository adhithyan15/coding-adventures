---
category: CI & GitHub Actions
---

# A medical ML workflow needs a reasoned Python pin deviation for its available wheels

The medical job passed its native/gradient/replay tests on Python 3.12, but the
repository metadata gate rejected that workflow pin against the global Python
3.13 default. Record the experiment's qualified numeric environment as an exact,
reasoned deviation in toolchain-pins.json instead of silently changing the
interpreter underneath published model and replay evidence. Qualify a later
minor-version upgrade separately, including its pinned numeric wheels.
