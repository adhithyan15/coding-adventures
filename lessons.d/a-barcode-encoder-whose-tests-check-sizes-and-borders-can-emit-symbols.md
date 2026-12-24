---
category: Rust
---

# A barcode encoder whose tests check sizes and borders can emit symbols no scanner reads

**What went wrong.** The Rust `data-matrix` crate passed 41 tests and could not
produce a single readable symbol. The tests checked symbol sizes, codewords and
a border pattern transcribed from the spec, and the spec was wrong too, so the
tests confirmed the bug.

**What fixed it.** A test that compares every module of every size with an
independent implementation, plus golden symbols decoded by a real scanner.

**What to do next time.** For any encoder whose consumer is a third-party
reader, test with that reader before calling the output scannable. On macOS,
Apple's Vision framework (`VNDetectBarcodesRequest`) decodes Data Matrix with no
extra install. Error correction can hide wrong modules from a scanner, so keep
the module-level comparison as well. Other language ports built from the same
spec need the same check.
