---
category: Python
---

# Fixed gap tuples should encode only their consumed fields

A locally fixed schedule tuple can still fail at runtime when its declared
shape and the consumer's unpacking disagree. Keep one canonical start/length
pair and assert it against the independent full schedule oracle.
