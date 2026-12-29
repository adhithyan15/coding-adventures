---
category: Testing & coverage
---

# Cached instrumented builds need not emit fresh build-script profiles

The first full instrumented P0c build produced five native test profiles and four
build-script profiles. A later test-only change reused instrumented dependencies
and build scripts, so its fresh directory correctly held only the five native
test profiles. A collector hard-coded the earlier total of nine and stopped
before reporting. Source, tests and profiles were not changed by that failure.

Discover the native test objects and retain every profile actually emitted by
the fresh run. Record that count independently from the executable count and
from previous build-script activity; cached builds do not promise to execute
build scripts again. Never manufacture empty profiles to satisfy a count.
