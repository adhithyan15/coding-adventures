---
category: Python
---

# Close a streamed generator explicitly when its consumer fails

A byte reader context can stay suspended across a generator's `yield`. If the
consumer's staging write raises, a plain `for` loop does not promise to close
the abandoned generator on every Python implementation. Relying on reference
counting can leak a network response or file handle on another runtime.

Wrap the owned generator with `contextlib.closing` at the consumer boundary,
including verified materialization and streamed transfer. Test a staging write
failure with explicit owned services and assert reader exit occurs before
staging exit, with no commit or retry. No monkey patching or real network is
needed to expose the lifetime contract.
