# R0b literal CPU qualification

Spec amendment `ae11e882de` preceded implementation. This slice keeps the R0a
grammar/data profile unchanged and lowers only literals/raw sequences to
target-independent public IR. Compilation always enters the checked VM boundary.
Source and raw-group spans are retained. The default is prefix `AtStart`, with
explicit WholeText/Search operation constraints and typed source/translation/
core refusals. No foreign frontend/snippet path or host runner is registered.

## Evidence stages

The first ordinary package test run passed 14 unit tests, 3 independent-model
tests, 1 offline native-observation test, 2 grammar/ledger tests and 2 doctests.
The tests retain six independently authored IR/value/span cases, a finite
Unicode/NUL input model, exact/one-under lowering budgets, checked core refusals
and owned faults for scope/order/spans, budgets, child ids and storage.

An independently prepared immutable fixture contains 111 source patterns and
5,370 scope/text cells. Its SHA256 is
`2eb9ff364756cd4e18e36d08c89dc9dde04e61de35050035855a12072b822bbe`.
Offline reference observations from a separately source-built Rosie v1.4.1
library have SHA256
`0b27d32a6a5338dae8cf3058a31320fdfa213bcc1fdd24c92f848d3fea7d7a56`.
The CPU tests pass all 5,370 retained cells and check successful (zero) native API
statuses, positive pattern handles,
raw JSON byte-span normalization and fixture/provenance identities. These are
the same finite cells in two evidence stages, not 10,740 independent examples.

AtStart is native prefix behavior; Search/WholeText are documented host adapters
for this fixed-literal-only profile. Native execution used 7,996 prefix queries
and all 111 unchanged sources compiled. The reference collector, build identity,
logs, source/loader metadata and raw frames are retained under
`evidence/r0b-reference/`. They are inert evidence, never a shipping provider.
This is not official prebuilt-binary parity or general Rosie compatibility.

## Local qualification

Source checkpoint `c42ed4d09e1926ae884ff7e878e1af388b746552`, tree
`a801fb224ad76c253aff24521d35aff85eb0307d`, passed the complete package BUILD
(capability analyzer plus all tests and doctests), `cargo fmt --check` and
`cargo clippy --locked -p safex-rosie --all-targets -- -D warnings`.
CI-S17 passed with the seven unchanged native exceptions materialized, the
base-bound Cargo inventory passed (71 approved names across 1,897 manifests),
the package-scoped monkey-patch check found zero findings, and lesson validation
passed. The dependency check verifies an existing `regex-syntax` exception in
another package; this crate adds only the local `safex-vm` dependency and acquires
no new third-party exception. The capability analyzer checks this package;
dependency-boundary analysis remains its documented G-1 gap.

The source-bound unit-only LLVM diagnostic reports `cpu.rs` at 224/227 lines
(98.68%), 26/26 functions and 206/212 regions. It uses the already built native
unit executable with a fresh profile and emits no LLVM warnings. The unique
annotated source-row union is 217/220; source-extent overlaps explain the
different LLVM line total. This run includes owned private fault hooks, excludes
test files, generated grammar tables and dependencies, and measures no branches.
`lib.rs` separately reports 348/356 LLVM lines, with 341/346 unique source rows.
These are finite coverage diagnostics, not general correctness or dialect proofs.

The combined four-test-object diagnostic is retained separately. Its two
hash-zero mapping warnings name only unused `CompiledPattern::translation`
instantiations in the official-observation and grammar test objects. Unit and
model objects have no such warnings; covered accessor instances are present in
the combined export. The combined 226/227 `cpu.rs` result is not the clean
unit-only headline. Exports, exact stderr, native object/profile/source hashes,
per-object attribution, annotated reports and pure line reconciliation are
retained under `evidence/r0b-coverage/`.

Local compilation uses a private Cargo target with
debug information disabled, incremental compilation disabled and one build job;
the crate's test profile retains opt-level 2, debug assertions and overflow checks.
Windows BUILD has not been locally executed. Generic checked-core operations
outside Boolean/selected-span queries acquire no Rosie qualification.
The root repository's full VM suite and the official source-build review are
separate evidence; this package report does not claim to have repeated those
jobs, run the official engine during Cargo tests, or measured SIMD/performance.
