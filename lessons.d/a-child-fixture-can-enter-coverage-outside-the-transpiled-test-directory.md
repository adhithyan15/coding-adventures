---
category: Testing & coverage
---

# A child fixture can enter coverage outside the transpiled test directory

D21h excluded dist-test/tests from Node coverage, then executed its fixed
packed-artifact driver directly from tests/fixtures. Child coverage correctly
collected that source MJS fixture, but the existing exclusion did not match it.
The successful12-group report consequently mixed fixture and library coverage;
the earlier library-only11-group report already exceeded the configured gates.

Inspect every reported file, including propagated child coverage. Exclude the
actual owned source-fixture path as well as transpiled test output, then rerun
and report library-only metrics. Do not count a fully covered fixture toward
production coverage or disable collection for the engine it exercises.
