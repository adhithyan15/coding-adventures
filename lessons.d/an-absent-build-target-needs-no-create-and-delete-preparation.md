---
category: CI & GitHub Actions
---

# An absent build target needs no create-and-delete preparation

Before a command that owns creation of a fresh build or metadata target, check
that the exact target path is absent and then let the command create it. Making
an empty directory and immediately removing it adds a cleanup operation without
proving anything about the tool's behavior. If the target is not absent, stop
and inspect its owner and contents instead of deleting it preemptively.
