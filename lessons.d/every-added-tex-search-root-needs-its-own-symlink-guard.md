---
category: Security boundaries
---

# Every added TeX search root needs its own symlink guard

The first paranoid-read implementation added `_shared` to `TEXINPUTS` but only
checked symlinks beneath each track's book directory. Independent security
review demonstrated that `\openin` of a basename in `_shared` followed a link
to a harmless outside sentinel despite `openin_any=p`. Whole-tree CI hygiene
blocked committed links, but the documented local driver did not.

Guard every explicitly added repository search root at the driver boundary.
Reject a linked/missing root, escaped resolution, nested links and scan errors
before materializing or compiling. Keep real-driver regressions for the shared
file and directory cases, as well as a positive ordinary shared-input compile.
A policy on a requested filename does not establish where its resolved file
lives.
