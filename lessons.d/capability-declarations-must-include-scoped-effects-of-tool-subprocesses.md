---
category: Security boundaries
---

# Capability declarations must include scoped effects of tool subprocesses

KILN09's initial capability update described its adapter's direct file reads,
writes and fixed-leaf resets, but omitted the pinned Go discovery subprocess's
directory enumeration and ordinary build/cache scratch deletion. Reviewing only
the wrapper code left known transitive effects undeclared.

Declare the subprocess's actual required operations and resources separately.
Keep the adapter's narrow reset grant narrow; add listing and scratch deletion
only within the fresh selected SDK/cache/tmp scope. A manifest correction is
not complete native-runtime capability conformance, hermetic-read evidence or
OS enforcement. Preserve the independent-analysis gap and qualify those claims
through separate review and runtime checks.
