---
category: Testing & coverage
---

# Required oracle accounting must reject unittest skips before reporting pass

The installed controller treated testsRun1 with no errors or failures as pass. A real skipTest in the required wrong-target oracle produced one skipped case and zero VM calls, yet that predicate reported pass. Retain the actual consuming-controller regression before repair. Check skipped, expectedFailures and unexpectedSuccesses as well as ordinary errors/failures before emitting pass. Pure admission compares consumed event records, but cannot discover a controller that falsely labels its own skipped result; actual result accounting belongs at that outer boundary.
