---
category: Security boundaries
---

# Privacy refusal boundaries need explicit lint rationale for discarding provider exceptions

A pure context-byte receiver deliberately catches arbitrary ordinary hash-provider failures and raises a fixed error outside the handler. Ruff correctly flagged the broad catch and discarded exception. Logging or chaining those private provider messages would violate this boundary. Keep the catch narrowly at the documented public boundary, explain the privacy reason in a local BLE001/S110 suppression, and test ordinary failures, invalid results, absent retained causes/context and propagation of BaseException cancellation. Sort the exact new import blocks before calling lint passed.
