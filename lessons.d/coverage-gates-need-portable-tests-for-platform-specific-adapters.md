---
category: Testing & coverage
---

# Coverage gates need portable tests for platform-specific adapters

The sensor-gap benchmark's Windows package job passed 113 tests and failed
its 95% branch-coverage gate at 85.09%. The six skipped Linux integration
tests had been the only exercise of several portable protocol paths.
Deselecting those same six tests locally on Linux also exposed a coverage
shortfall.

Keep native tests for actual process and kernel behavior. Exercise shared
ordering, failure, and cleanup behavior using narrow local bindings in
portable tests. Check unsupported-host refusal on the host that implements
it. A local deselection run helps identify gaps, while the actual Windows
package job remains the Windows qualification gate.
