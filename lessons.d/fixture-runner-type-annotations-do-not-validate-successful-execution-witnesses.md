---
category: Security boundaries
---

# Fixture runner type annotations do not validate successful execution witnesses

The initial KILN09 runner orchestration trusted the annotated result type.
Python considers `False == 0`, and a fake or substituted provider could return
mutable or oversized streams or a signal status alongside expected text. Such
values could satisfy a success or negative-control comparison without being an
admitted execution witness.

Validate exact integer statuses, immutable byte streams and stream bounds before
checking runtime expectations or a linker diagnostic. A stale-link control
requires an ordinary nonzero exit and its specific fingerprint diagnostic;
signal termination is not that witness. Test malformed values through the
injected port, not only by directly testing the metadata validator.
