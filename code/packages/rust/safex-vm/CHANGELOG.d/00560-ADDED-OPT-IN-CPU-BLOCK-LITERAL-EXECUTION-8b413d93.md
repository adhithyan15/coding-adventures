### Added - opt-in CPU block literal execution

Added a private safe Rust 16-byte mismatch-mask kernel and explicit CPU bulk
options, separate from semantic IR and plan facts. Blocks stay off by default.
Full block budgets and slice bounds are checked before kernel entry; exact
matching/mismatch-prefix charges preserve reference errors and scalar tails.

Per-call reports identify completed block calls and the kernel that returned,
with no host observer or CPU probing. Tests cover every 16-bit mask, byte pairs,
block/Unicode boundaries, reference/scalar/blocked event-model comparisons and
injected bad-mask/budget-bypass controls. Actual SIMD and performance evidence
must bind inspected/executed artifacts; this is not per-pattern AOT or GPU code.

Qualified the corrected complete-header profile with trace/nontrace BUILD,
finite/seeded checks and a fresh x86-64 artifact. Retained linked SSE2 inspection
and a scoped 49-cell diagnostic, including early-miss and wrong-length gaps;
blocks remain opt-in and no broad speed/coverage or archival-artifact claim is made.
