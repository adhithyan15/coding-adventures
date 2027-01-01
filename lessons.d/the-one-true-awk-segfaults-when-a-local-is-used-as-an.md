---
category: Testing & coverage
---

# The one true awk segfaults when a local is used as an array and then as a scalar

**What went wrong.** `bvm_open` reused a local, `line`, first as the array filled by `split` and later as a string. `/usr/bin/awk` (version 20200816) did not report it: it died with a segmentation fault, only on the failure path that reached the assignment.

**The fix.** One name, one kind of value. Give the array and the string different parameter names.

**What to do differently.** Run every error path under the real interpreter, and read "Segmentation fault" from a script language as a probable script bug.
