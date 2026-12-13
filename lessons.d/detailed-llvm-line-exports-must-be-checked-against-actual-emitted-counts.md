---
category: Testing & coverage
---

# Detailed LLVM line exports must be checked against actual emitted counts

The first VER35bt actual18-frame run reached a successful isolated detailed
export, then correctly refused its data: summary LF/LH were959/152 while the
sorted unique DA block contained944/146lines. Unit fixtures had assumed those
two metrics necessarily counted the same units. Preserve this failed evidence
and investigate the exact pinned producer instead of weakening a count guard
or calling the run passed.

Pinned LLVM23 CoverageReport::prepareSingleFileReport adds per-instantiation-
group function summaries into FileCoverageSummary. In contrast, the LCOV DA
writer iterates merged whole-file coverage segments. Overlapping function
regions therefore have different aggregation semantics. Preserve the strict
same-count receiver profile for callers that require it; a separately named
LLVM file-line profile must model both metrics explicitly, retain source/row/
budget guards and avoid claiming they were reconciled by equality. Keep exact
raw summary correspondence and log independent mapping/metric reconciliation
as additional work. Commit the corrected semantics before changing code, add
an overlap regression and rerun actual isolation plus independent review.
