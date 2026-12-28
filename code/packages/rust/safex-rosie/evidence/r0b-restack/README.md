# R0b actual-parent restack qualification

The syntax parent #24005 merged at its reviewed head
`0e79365cd7cf6c5c00c6e61f6d59cf71b2ca0051` as squash
`fa431679d9f2fc74e55830536dfdc846be747ad2`. The guarded receipt proves
S^+P tree equality, actual initial inherited-main baseline, final-parent
ancestry, unchanged R0c snapshot and normalized own-patch equality. The two
full own patches are retained in deterministic gzip; no manual conflict
resolution was needed. Open-PR test merge IDs were never used as merge proof.

Source checkpoint `58207bfa240d572f9b2fb946d589c535251ca0c0` has tree
`905b6336a1f56148ecaa45c1ea5bfb89805ce073` and independently passed source
security review. The complete package/grammar/spec and relevant VM/grammar-tools/
lexer/parser/state-machine/sha256/zeroize sources match old Ready R0b. The
mainline Cargo workspace and lock changes were retained. Fresh qualification
uses a separate private target, debug info zero, incremental disabled and one
build job. Original R0b coverage/native/profile/export target remains untouched;
21 bound historical identities were passively rehashed. No new coverage run or
performance claim is made, and historical percentages do not describe this run.

Complete BUILD passed 14 unit tests, 6 integration tests and 2 doctests. Direct
capability analysis passed 6 files/52,829 bytes, with four dependencies still
unanalyzed (G-1), not whole-graph certification. Package-only fmt, all-target
Clippy with warnings denied, shipping-library check, Cargo inventory (71 approved
names/1,898 manifests), CI-S17 (seven inherited findings), scoped monkey policy
(12 files, zero findings) and lessons pass. Windows BUILD was not locally run.

Two initial diagnostics remain explicit. The first apply refused before any
child mutation because a newly reconstructed no-checkout snapshot lacked its
index; initializing that empty snapshot with read-tree made the exact-clean
preservation predicate truthful. A mistaken local fmt command included --all,
reported unrelated workspace diffs and was terminated with exit143; it was
read-only and never counted as a package pass. The later package-only fmt passed.
The existing lesson a-package-scoped-cargo-fmt-check-must-not-include-all applies.
No CI job was cancelled and no source was reformatted.

The manifest binds inert scripts, source/merge/check receipts, original and
compressed bytes, logs, native object identities and the independent source
review. No script is invoked by the reusable frontend. This finishing report
requires independent exact-tree evidence review before Ready/release; it is not
a new dialect, safety proof, performance result or wider conformance claim.
