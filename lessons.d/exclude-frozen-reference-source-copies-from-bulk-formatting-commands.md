---
category: Python
---

# Exclude frozen reference source copies from bulk formatting commands

A formatter glob selected both newly authored runner code and a frozen copy
of an earlier reference helper. The original helper stayed unchanged; its
local copy was restored byte-for-byte and rechecked before any execution.

Use an explicit list of editable source files, keep immutable reference copies
outside formatter selection, and verify their original identity after tooling.
A restored copy does not inherit a new helper review or establish that any
planned process or negative control ran.
