# Composed snippet joins: finite regression scope

Four focused tests confirm SFX-C1 at supported SafeX source/module boundaries:
individually linted optional fragments become ambiguous when captured at a join;
individually fitting expansions exceed the shared budget when combined; hiding
captures from returned results does not remove repetition-placement checks; and
an owned refusing loader is not invoked before parameter admission or replaced
by a fallback. The tests check specific typed diagnostic reasons and call counts.

The ambiguous join can be described by inert lower_ir output, but the checked
VM constructor still refuses it. Source/linking success is not executable
authorization. No new API bypasses that boundary. The same language/VM source,
Cargo manifests/lock, BUILD recipes and capability declaration remain unchanged
from main. Future cross-frontend provenance composition in SAFEX23 §8 is not live
and is not established by these cases. No general absence-of-bugs proof follows.

Spec-first 9a910c8b881ecc344aed0c7d865056e7e93a48b3 precedes test checkpoint
f43a3a0b6cd7ffdfe6ef2101a6b5bb18829d2f7c. The branch was created from main
6b6203e1d578881d50059bdc34cea3c3a6e306ea, already including the Go-only change.
Language/VM source, Rust manifests/lock, BUILD recipes and capability declaration
remain byte-identical to that base. No production implementation was changed.

Rust1.100.0 Linux: the four focused regressions pass. Full bash-e BUILD passes
194 tests across28 unit/integration/documentation suites, including the four new
cases and4 documentation tests. Seven existing long campaigns remain ignored.
Formatting and all-target warning-denied Clippy pass. Capability analysis passes
20 library-source files with five explicit G-1 dependency warnings, not a
transitive authority certificate. Cargo policy71names/1,896manifests, CI-S17 and
lesson validation pass with no allowance change. No production code changed and
no new line-coverage percentage is claimed. Windows recipe is unchanged but was
not executed locally. Exact-tree security review and secret scan precede release.

## Integration with the merged scalar CPU backend

A separate warehouse checkpoint, `8aee973a02173b05561ee26e7db62829edefa275`,
merges current main `49609ddb118dcbf307b43a9433c5b88abe2f2fb7` into the same
composition slice. Main includes the expected scalar execution PR #23952 head
`51b48c20d27bb928a4d3d7112646595c6c1c6446`, squash
`50799cef615b44a037ebcebabbf1b9ad852024d9`. No composition test or production
source was edited for this integration recheck.

On Rust 1.100.0 Linux, `bash -e BUILD` passes all 194 tests across 28 suites;
the seven existing long campaigns remain ignored. Incremental compilation was
disabled; BUILD retains its optimized package settings, overflow checks and
debug assertions. The captured log has SHA256
`7eadcd34e16b9ca7fffe69a6204593961d7e77126e98615e3ace3638f286b97f`.
This additional check does not change the open regression PR's head, certify
other warehouse optimizations, or establish cross-frontend composition.
