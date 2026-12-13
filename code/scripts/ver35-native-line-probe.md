# Owned isolated mapped-line export

`ver35_native_line_probe.probe_native_lines` accepts only the existing trusted
toolchain/compiler pins/source digest, LLVM pins/root and optional Docker
arguments. It retains the fixed source and admits LLVM resources before tools,
then owns a fresh complete native summary measurement. The original summary
entry retains its seventeen-frame behavior and result shape.

The entry re-admits the owned instrumented ELF/projection/identity and bounded
nonempty merged profile, and checks the retained source and new LLVM catalog
against that measurement's source/version context. It adds one fixed
`llvm-cov export --skip-functions` runtime case in a separate offline root.
All other flags/paths match summary export. Runtime library bytes/identities,
ordinary compiler context, input reservations, budgets and verified cleanup
remain mandatory; Rust compilation and raw profile-capture use refuse.

The explicitly selected LLVM file-line receiver independently validates bounded
LCOV mapped lines using the retained source. Function-group-summed summary
lines and merged unique whole-file lines retain separate counts; their
independent reconciliation/mapping completeness stays unestablished under
#21303. Its normalized summary must equal the original measured
summary **byte for byte**. Internally valid changed counts, unsupported records,
unconfirmed cleanup or changed context refuse. No native profile/ELF parser
runs on the host, and no caller supplies native/profile/report/command data.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_native_line_probe.py

A fresh complete composition has18frames, including all original17and the
separate detail export. Successful composition reports finite measured
instrumented source mapped lines and uncovered mapped IDs for selecting more
controls. Lower-level receivers retain reported-data-only states. Unmapped
source, branch/region/compiler-library coverage, production artifact coverage,
authenticated origin/receipts, semantics/effects and eligibility remain
unestablished/unmeasured/unevaluated. Low coverage calls for meaningful extra
controls, without lowering a gate. F13 remains unavailable; no package,
registry or real key/account action occurs.

See [VER35bt](../specs/VER35bt-isolated-native-line-export.md),
[VER35bu metric correction](../specs/VER35bu-distinct-llvm-file-line-metrics.md),
[reported mapped lines](ver35-native-coverage-lines.md) and #21300.
