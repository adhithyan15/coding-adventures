---
category: Testing & coverage
---

# Cfg-gated empty trace vectors need a concrete element type in every feature build

A test snapshot inferred `Vec<u8>` from `meters.trace.clone()` with the trace
feature enabled, but used an unconstrained `Vec::new()` when the feature was
disabled. The entire trace phase passed before the nontrace build found the
type error. A trace-only pass therefore did not qualify the package.

Give both snapshots an explicit `Vec<u8>` type and test both feature modes.
Under trace this is the type already fixed by the meter field; the annotation
adds no conversion or runtime operation. Preserve the failed phase and its
source binding, recompile all trace targets and run focused affected controls,
then complete the failed nontrace and remaining qualification phases. Report
that continuation honestly rather than claiming one complete run at the final
revision or repeating unaffected long-running tests for a type-only fix.
