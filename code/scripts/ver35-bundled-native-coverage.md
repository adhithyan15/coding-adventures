# Isolated native measurement for fixed statement fixtures

`ver35_bundled_native_coverage.probe_bundled_native_coverage` accepts only trusted
compiler/metadata/support/source-set and LLVM inputs plus optional Docker. It
admits original source/LLVM snapshots before tools and owns every subsequent
version, source-identical production/instrumented capture, profile merge and
export. No restored report, native, profile, source or command override exists.

Thirty frames use26owned image lifecycles: two version commands in one root,
22production/instrumented statement frames, four merger cases in one root and
two separately cleaned exports. Each processing root reuses the existing LLVM
stager/offline compiler lifecycle, retains the actual tool catalog and checks
all reported status/stream/case/argv data again. The compiler LLVM library must
match the independently admitted LLVM asset, and selected catalogs agree with
both fresh build contexts.

Ten nonempty opaque profiles are capped individually at512KiB and together at
2MiB. A new positive merger explicitly lists only those ten paths. An alias is
used solely by the original malformed/missing/mixed negative controls. Native
formats are interpreted only by pinned LLVM tools inside offline unprivileged
roots. Exports retain the original instrumented native, merged profile, source
manifest and both original source members. A changed host pathname cannot
replace retained export bytes.

Independent pure decoders admit both original LCOV exports from original source
bytes. The detailed export's normalized summary must exactly equal the separate
summary bytes. Results retain per-file and aggregate function-group sums and
unique-file line coverage as separate units, including observed zero-hit DA
lines. Reported data is not repaired or relabeled to obtain correspondence.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_bundled_native_coverage.py

The measurement covers **instrumented fixed statement fixtures only**. Other
producer modes, omitted physical lines, independent mapping completeness and
summary reconciliation, SDK/compiler libraries, branches/regions, production
artifact coverage, semantic/effect/source/origin/consumer-context closure and
release eligibility remain unresolved. Low coverage is a gap to investigate,
not a passing baseline or reason to weaken a gate. No package code executes;
no registry or signing action is available. See
[VER35db](../specs/VER35db-bundled-native-coverage.md), #21359 and #21303.
