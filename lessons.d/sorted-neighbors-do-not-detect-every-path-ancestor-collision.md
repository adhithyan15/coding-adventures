---
category: Security boundaries
---

# Sorted neighbors do not detect every path ancestor collision

The first native-capture validator compared only neighboring sorted paths
when rejecting file/ancestor collisions. That misses `a`, `a-b`, `a/child`:
the unrelated middle name separates the ancestor and descendant. Source
inspection caught the issue before publication.

For each admitted path, look up its actual slash-delimited prefixes in the
bounded set of prior names. Also check source/output collisions across sets.
This finds ancestors without a full all-pairs source scan. Preserve a direct
regression with the intervening sibling, not only adjacent `a`, `a/child`.
