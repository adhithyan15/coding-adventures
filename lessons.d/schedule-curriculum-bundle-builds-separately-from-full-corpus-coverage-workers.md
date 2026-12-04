---
category: Testing & coverage
---

# Schedule curriculum bundle builds separately from full corpus coverage workers

A local Language Ladder production bundle was killed with exit 137 after
transforming 77,534 modules while two full-corpus coverage workers and two
native book builds were running. The cgroup has a 16 GiB memory limit and
reported an OOM kill; the host-level free-memory display alone was misleading.
The downstream type checks had already passed.

Run the bundle after the corpus coverage workers release memory. Preserve the
canonical build and bundle-size checks; an interrupted build is not a passing
validation result. Inspect the cgroup limit and memory events when choosing
local concurrency, rather than scheduling only by CPU count.

The unchanged production build and bundle check passed when rerun after the
coverage suite finished, under the same 16 GiB cgroup limit. No build setting,
coverage threshold, or runtime security boundary needed to change.
