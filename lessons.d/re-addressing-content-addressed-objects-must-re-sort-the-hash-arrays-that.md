---
category: Python
---

# Re-addressing content-addressed objects must re-sort the hash arrays that hold them and then replay the store

A hash that changes can change its place in a sorted array. PR #22891 gave ten
execution witnesses new hashes but kept the old order in the bundle that lists
them, so replay refused it. Only Linux CI saw this: the replay needs process
containment that macOS does not have. After re-addressing, re-sort every hash
array, re-address whatever holds it, and run `adj_stdlib_provenance.py verify`
on Linux before pushing.
