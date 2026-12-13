# Isolated complete native callee measurement

`ver35_callee_coverage_probe.probe_callee_native_coverage` owns two LLVM version
roots, fresh86-frame complete capture, four isolated merge controls and two
separate exports:94frames. Inputs are only explicit trusted compiler/support/
metadata/LLVM pins and roots, expected producer-source digest and optional
Docker. It accepts no restored report/native/profile/source/command override.

The positive `llvm-profile-merge-callees` command explicitly lists the42fixed
profile paths. It excludes the compatibility alias used only by the unchanged
mixed-negative control. Missing and malformed negative controls retain their
original paths/bytes/commands. Earlier measurement entry points, native source
and80standard/112capture vectors stay unchanged.

Independently re-admit retained source, pinned LLVM snapshot/version/library,
proper instrumented ELF/projection/native identity and selected runtime tools
against the build catalog. Require exact42capture keys, one case/profile/argv
per matching session schema/selector and matching runtime catalogs. Each raw
profile is nonempty/bounded/canonical and all profiles together at most2MiB.
Every processing root must independently preserve the versioned tool catalog.

Native LLVM parsing occurs only inside the existing bounded offline/nonroot/
read-only runtimes with confirmed cleanup. Host-side work uses passive ELF and
pure bounded LCOV admission. Summary and unique-file-line exports are separate,
with exact normalized summary correspondence. Keep function-group line sums
and unique-file line metrics in their own units; retain uncovered mapped IDs
and explicit unresolved mapping completeness/reconciliation (#21303).

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_callee_coverage_probe.py

Results describe only this producer/context's exercised instrumented behavior.
They do not establish branches/regions/compiler-library completeness,
production-artifact coverage, authenticated source/metadata/tool origin,
semantic/effect closure or eligibility. Historical51/55and827/969evidence is
not inherited. F13 stays unavailable. No package code, registry, key or account
operation occurs. See [VER35cm](../specs/VER35cm-isolated-callee-native-measurement.md),
#21328 and the [opaque capture contract](ver35-callee-coverage.md).
