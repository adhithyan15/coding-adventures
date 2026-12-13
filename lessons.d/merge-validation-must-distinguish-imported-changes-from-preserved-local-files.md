---
category: Testing & coverage
---

# Merge validation must distinguish imported changes from preserved local files

The warehouse integration check compared the staged paths changed since its
previous head with the upstream blobs. Its expected exceptions also listed two
conflict resolutions that deliberately retained the previous warehouse bytes.
Those files were therefore absent from the changed-path set, and the guard
correctly stopped before committing even though their contents were preserved.

Check imported paths against upstream and check retained paths against the
previous head as separate exact-byte assertions. Inspect each combined file
against both parents. Do not add unchanged files to the imported-path exception
set or weaken a mismatched guard without checking the actual blobs.
