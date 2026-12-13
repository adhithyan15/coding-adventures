# Isolated instrumented source measurement

`ver35_native_coverage_probe.probe_native_coverage` owns a fresh version/context
probe, original production/instrumented definition fixtures and pinned LLVM
snapshot. It accepts the existing trusted toolchain/compiler inputs, external
source digest and LLVM pins/root; it accepts no native/profile/source/report
or command override. The fixed source is retained and digest-checked before
tools. Raw ELF bytes/projection/identity, four bounded nonempty profiles,
source description and tool catalogs are re-admitted from this invocation.

Build-only linker roles remain distinct from the ordinary compiler runtime
subset. Every selected runtime role must match its build identity, and all
fixture and processing runtime contexts must equal the version probe's
context. The independently pinned LLVM library must match actual staged
compiler bytes. A matching hash/context is consistency evidence under trusted
immutable host/adapter preconditions, not authenticated origin or a receipt.

The existing offline nonroot/read-only lifecycle merges exactly four profiles
with explicit files, `--failure-mode=any`, sparse output and one merge thread.
The same immutable merge image runs three separate negative roots: malformed
one-byte NUL, missing file, and valid plus malformed input. Each requires its
exact pinned status/refusal text and no ordinary output artifact. An unrelated
error cannot satisfy the control, and a bad input cannot be silently ignored.

A separate offline export root receives only the retained merged profile,
instrumented ELF and exact source. Fixed `llvm-cov export` emits a bounded
line-only LCOV summary for that source. Native profiles and ELF coverage are
parsed only inside these constrained roots. The host uses the independent
pure summary decoder and retains original lower-level unqualified states.
Image/case resource limits, library context and verified teardown stay required.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_native_coverage_probe.py

A complete fresh run has17frames: two versions, ten production/instrumented
fixtures, four merger cases and one export. Only successful processing reports
measured **instrumented source fixture** function/line counts. The underlying
summary receiver remains reported data; origin authentication and production
artifact coverage remain unestablished. Branch/region/compiler-library coverage
is unmeasured. Missing/low coverage calls for additional meaningful controls,
and does not establish semantic/effect completeness, capability honesty or
release eligibility. F13 remains unavailable; no registry/key operation occurs.

See [VER35br](../specs/VER35br-isolated-native-profile-summary.md),
[summary receiver](ver35-native-coverage-summary.md) and #21292.
