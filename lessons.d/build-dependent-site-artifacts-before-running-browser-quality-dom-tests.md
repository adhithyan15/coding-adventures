---
category: Testing & coverage
---

# Build dependent site artifacts before running browser-quality DOM tests

The Blog suite includes a Products DOM quality check that conditionally skips
when `products/dist/products/index.html` is absent. Running the Blog suite while
the Products reproducibility test was cleaning and rebuilding that directory
produced 42 passes and one skipped check. That was not complete quality evidence.

Build and verify Products first, then run its consuming Blog checks against the
finished artifact. Do not treat these suites as independent parallel work, and
inspect pass/skip counts rather than just the process exit code. Regenerate the
real optional activity feed when required by the Products target; do not fake
data or weaken selectors to satisfy the check. A missing required artifact must
be visible in qualification evidence, never described as a passing DOM audit.
