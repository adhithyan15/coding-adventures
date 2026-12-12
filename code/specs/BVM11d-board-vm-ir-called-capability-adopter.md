# BVM11d — Rust IR capability-classification adopter proposal

**Status:** proposed; do not implement until this exact shape is accepted.
**Base inventory:** `origin/main` at `87f689c340f263048483d63fffbf0ffa268e98e6`.
**Roadmap contract:** BVM11 review head `79fe3ce7eeb3c419d5dd56b4988d8d1323b9f864`; this proposal depends on that roadmap being adopted.
**Owner package:** `code/packages/rust/board-vm-ir`.
**Evidence profile:** native Warrant WX-E `vectors`, named examples, one model-only finite lemma; no subject property/fuzz suite.

This is a deliberately small first IR evidence slice under BVM11's staged
adoption contract. It binds the existing public
`board_vm_ir::called_capability(Op) -> Option<u16>` function. It does not
establish evidence for parsing, decoding, validation, runtime behavior, the
other IR exports, or the whole `Op` domain. The BVM-VER-03 queue remains open.

## 1. Real subject and exact type mapping

`board-vm-ir/src/lib.rs` publicly defines the 19-constructor `Op` enum and the
free function `called_capability`. The function returns `Some(id)` for
`CallU8(id)` and `CallU16(id)`, widening the former without changing its
numeric value; it returns `None` for the other 17 variants. The Warrant subject
must use this public export. It must not reimplement the match as the subject.

The Warrant type declares every constructor and its payload type:

```text
variant Op = Halt | Nop | PushFalse | PushTrue
  | PushU8(id: U8) | PushU16(id: U16) | PushU32(id: U32)
  | PushI16(id: I16) | PushBytes(offset: U16, len: U8)
  | Dup | Drop | Swap | Over
  | JumpS8(id: I8) | JumpIfFalseS8(id: I8) | JumpIfTrueS8(id: I8)
  | CallU8(id: U8) | CallU16(id: U16) | ReturnTop

op called_capability(op: Op) -> Option<U16>
```

The native binding maps this exact shape to `board_vm_ir::Op`, including
positional fields for tuple variants and named fields for `PushBytes`, and
binds `export=called_capability`, `args=Op`, `ret=opt<u16>`, and
`faults=flip-result-bit`. No export shim, new Warrant syntax, generator
semantics change, or fuzz target is part of this proposal.

## 2. Input domains and independent expected values

Use two pinned TFV tables. A separate all-`None` table is intentionally not
used: it would not be discriminated by the `flip-result-bit` fault and the
native generator rejects such a non-discriminating table (W0601).

| Table | Rows | Stated domain | Expected result | Probe SHA-256 |
|---|---:|---|---|---|
| `call_u8` | 256 | Every payload of `CallU8`, `0..=255` | `Some(U16(id))` | `b002d7963c83a627a99bb3f2678ed4cab97f1fcd955ee98460e72557a034cf6b` |
| `call_u16` | 65,536 | Every payload of `CallU16`, `0..=65,535` | `Some(U16(id))` | `19fcc3a757e2c90430f3aad5406413f5f2e6432b56f6587717d2e464f78be858` |

A standard-library-only Python fixture producer computes those rows directly
from the declared mapping above. It must not import `board-vm-ir`, the Rust
implementation, generated Rust, or expected values copied from a Rust test.
It writes deterministic TFV bytes and has a `--check` mode. Pin each table's
path, SHA-256, and row count in Warrant. The two row domains are complete for
their named call constructors. They do not make the function exhaustive over
all `Op` values.

Represent the other 17 constructors with named Warrant examples, one example
per variant, all expecting `None`. Use explicit payload samples at edges where
available: `PushU8(255)`, `PushU16(65535)`, `PushU32(4294967295)`, a negative
`PushI16`, `PushBytes(65535, 255)`, and signed jump payloads. Include two
additional positive examples, `CallU8(255) -> Some(255)` (`narrow_call`) and
`CallU16(256) -> Some(256)` (`wide_call`), so the example fault control is
known to discriminate. These are named bounded points, not full payload
domains. Keep each `None` result in an example rather than an all-`None` table.

The independent oracle's complete rules are: calls return their input ID as a
`U16`; every other constructor returns `None`. The generated tables supply the
complete two call payload domains. The 17 examples cover the non-call
constructors only at their written values. Report the descriptor and observed
row counts. Do not call the whole subject input domain exhaustive or infer a
package-wide coverage label from these rows.

## 3. Model-only lemma and evidence limits

The existing no-fuzz native generator requires a claim. Add exactly one
model-only finite lemma:

```text
claim u8_widen_roundtrip:
  forall id: U8. wrap<U8>(widen<U16>(id)) == id
```

This checks the model's fixed-width widening and wrapping over all 256 `U8`
values. It has no subject call and earns no source evidence. Do not add a
subject `forall`: the current native generator registers property and fuzz
suites for quantified subject claims, and this adopter must not filter or
zero-iteration a fuzz suite. Do not call this lemma a proof about
`called_capability` or about any parser/validator behavior.

## 4. Negative controls and real-source mutations

The `flip-result-bit` fault must make the real-export `narrow_call` example
body and the table body fail when evaluated with the fault. The generated native
negative-control row passes when it observes that expected failure and records
`caught_by`. Both tables contain only `Some` outputs, so either can discriminate
the fault. The current native manifest reports only the first table that catches
it (`call_u8`); do not claim that this aggregated row separately controls
`call_u16`. Likewise, the aggregate native example negative-control row reports
`caught_by=narrow_call`; it does not separately credit `wide_call`. Run the
existing `warrant_negctl.py --expect-failure-id` judge against the exact
`warrant/board_vm_ir/example/narrow_call` ID with the matching evidence filter
and `flip-result-bit`. The external judge accepts the expected failure; it does
not emit the native manifest's `caught_by` field. Do not add table IDs to the
external judge. The separate CallU16 source mutant below must fail the actual
`wide_call` example and `call_u16` table, proving that the wide result path is
exercised. This mutant is distinct from the native adapter-fault control.

Separately run bounded mutations against a temporary copy of the real
`board-vm-ir` source with the generated harness and pinned evidence unchanged:

1. **Call-result mutation:** truncate the `CallU16` result through `u8` before
   widening it again. Require the actual mutant run to report failures in both
   `wide_call` and `call_u16`; a compile error, stale-source refusal, or generic
   nonzero exit is not a caught mutation.
2. **Non-call mutation:** change only `Halt` from `None` to `Some(0)`. Require
   the actual mutant run's manifest to mark `none_halt` as failed. This proves
   the sampled non-call behavior reaches the real export.

For each mutation, regenerate/check only the immutable evidence inputs before
copying the package; then execute the unchanged generated harness against the
mutated source. Compute the `warrant-src-v1` digest from the copied source and
require it to equal the mutant run's `source_sha256` and differ from the clean
run. Capture the observed failed test IDs and table rows from that run; never
check in guessed pass/fail output or treat a generic failure as mutation
detection. Use an exclusively owned system-temporary directory for source,
target, output, and manifest. Preserve symlinks while copying so the controller
can reject them, then validate that every source/manifest write target remains
under the owned copied-package root and that every path component is a regular
non-symlink/non-reparse entry. Write through a same-directory temporary file,
recheck containment immediately before atomic replacement, and test escaping
symlink targets against untouched sentinel files. A timed-out child and its
descendants must be terminated before cleanup. No mutation may patch the
working checkout.

## 5. Fresh run outputs and build integration

Use the existing native generator and evidence manifest, not another verifier.
The adopter must run `gen_evidence --check` against the current Warrant,
bindings, and pinned fixture bytes, then execute the real package harness with
a fresh, owned `WARRANT_EVIDENCE_OUT` path that did not exist before launch.
Read the committed baseline bytes from
`git show HEAD:code/packages/rust/board-vm-ir/evidence/test-manifest.json`;
require the child to create that run's fresh manifest at the absent
`WARRANT_EVIDENCE_OUT` path as a regular non-symlink file, then compare its raw
bytes exactly with the committed HEAD baseline. The generated-harness and
fixture checks must also compare newly generated bytes with the committed HEAD
inputs, not a stale workspace output. Repeated runs must not read a stale
manifest or output directory. Preserve the existing manifest schema and record
only fields it supports: source/spec digests, seed, suite outcomes, rows/cases,
table digest/verdict, and `caught_by`. The exact-head receipt, not new manifest
fields, records commit, pinned toolchain, commands, and observed domain counts.
Resolve the selected system temporary parent before creating the owned output
directory: `test-bootstrap` rejects symlinked or reparse-point parent
components, and macOS temporary paths may use a `/var/folders` alias. Preserve
that path guard in the writer instead of passing it a non-canonical temp path.

The eventual package BUILD and BUILD_windows must run fixture regeneration
checks, Warrant generation `--check`, the generated test, the external example
negative control, and both source mutants through a bounded fresh-output
controller. Reuse the corrected `run_board_vm_crc_evidence.py` controller
design: shell-free bounded child invocation, scoped environment, owned
per-run temporary directory, timeout process-tree cleanup, and fail-closed
manifest/TAP validation. Give the IR wrapper its own name and tests; do not
change shared generator semantics or build a second evidence judge.

Register the exact IR inputs in the Go build tool's package matcher and digest
rules, with positive routing and lookalike negative controls. The paths include:

- `code/specs/board-vm-ir.warrant`;
- `code/specs/fixtures/board-vm-ir-v1/call-u8.tfv` and `call-u16.tfv`, the
  independent producer, its tests, and fixture README;
- `code/packages/rust/board-vm-ir/evidence.bindings`,
  `tests/warrant_evidence.rs`, `tests/generated/warrant_evidence.rs`, and
  `evidence/test-manifest.json`;
- `code/packages/rust/board-vm-ir/BUILD`, `BUILD_windows`, and Cargo metadata;
- the IR fresh-output controller/test, mutation controller/test, and the
  existing `code/scripts/warrant_negctl.py` path.

### BVMS-57 — keep protocol-only tests out of the IR build

Both IR build fronts must run the IR-specific fresh-output test and mutant
acceptance checks, plus the shared `test_warrant_negctl.py` suite. They must
not run the CRC-only `test_run_board_vm_crc_evidence.py` module. Its real CLI
test calls the CRC runner with its defaults: it reads
`code/packages/rust/board-vm-protocol/evidence/test-manifest.json` from `HEAD`
and runs `cargo test -p board-vm-protocol --test warrant_evidence`. That is a
protocol test owned by the protocol package, not evidence required by the IR
adopter. The CRC-only `test_board_vm_crc_mutant.py` module also tests the
protocol's checker independently; it is already absent from the IR build
fronts. The IR has its own mutant checker and test.

The IR wrappers may import shared production helpers from
`run_board_vm_crc_evidence.py` and `check_board_vm_crc_mutant.py`; keep those
exact helper files in both adopters' selection and hash inputs. Keep
`warrant_negctl.py` and its shared tests in each adopter that imports or runs
them. Keep both CRC-only test modules and the protocol manifest in the
protocol-only input list; exclude the two test modules from the IR input list.
The IR package has no execution dependency on `rust/board-vm-protocol`, so do
not add a `deps=rust/board-vm-protocol` edge to either IR front or its Cargo
manifest. Retain the IR package's real Warrant-generator prerequisite.

The acceptance regressions must pin both frontend command lists and the Go
direct-input selection and package-hash boundaries. A change to protocol
`src/` or its evidence manifest must select and change the protocol package's
own hash, without matching an IR direct input or changing the IR package's
own hash. Changes to either CRC-only test module must select and change the
protocol hash, not the IR hash, among these two adopters. Changes to either
imported shared helper must select and change both adopters' own hashes. Verify
these relations in an owned temporary repository using the production direct
input dispatch and hasher; do not mutate workspace protocol sources or
committed evidence manifests. Do not assert that the full affected-package
plan excludes IR: packages that depend on both adopters may pull IR in later as
a prerequisite. Leave the existing global prerequisite and dependent closure
unchanged. The IR `run_board_vm_ir_evidence.py` acceptance remains in both
build fronts and must still compare a fresh IR manifest to its own committed
`HEAD` baseline.

Do not match all of `code/specs`, all of `code/scripts`, or lookalike fixture
paths to `board-vm-ir`. The generator package and its transitive dependencies
remain inputs of the evidence build; describe and hash their actual dependency
scope rather than claiming they are absent from the run.

## 6. Qualification and honest scope

Before calling the slice accepted, run the fixture producer/check, native
Warrant generation `--check`, fresh debug and release evidence tests, the
external example control, both source mutants, package BUILD and BUILD_windows,
scoped strict Clippy and formatting, and production-source coverage with inline
test functions excluded. Report actual analyzer commands and the scanned
package/dependency scope. `required_capabilities.json` is a declaration, not
an analyzer result. Measure coverage only on `board-vm-ir` production source;
exclude generated/test code and dependencies from that denominator, with over
80% as the floor and 95% the target. State any unavailable host/target checks
explicitly; do not claim native AVR execution from an x86-only toolchain.

This slice provides evidence only for the bound capability classifier over
the two complete call-operand domains and the written non-call examples. The
other `Op` operand products, bytecode module parsing, instruction decoding,
stack/control-flow/capability validation, required-capability collection,
error mappings, runtimes, other language lanes, and physical-board behavior
remain open.

## 7. Compatibility probe record

A temporary WX-E compatibility probe on the real unchanged `board-vm-ir`
source compiled and ran this split-table shape with the current native
generator. It observed 24 passing TAP points: 19 examples, the 256-case
model-only lemma, two passing tables (256 and 65,536 rows), and two negative
controls. The temporary tables were 13,756 and 4,095,444 bytes, with the
probe digests shown above. Its native table negative-control row reports only
`caught_by=call_u8`, and its native aggregate example negative-control row
reports `caught_by=narrow_call`. The external example judge observes and accepts
the expected `narrow_call` failure; it does not produce a `caught_by` field.
Separate source-mutation gates for the `CallU16` and non-call arms are therefore
required. The probe confirmed the binding shape and existing
`flip-result-bit` support; its files, manifests, hashes, and passing results
are scratch artifacts, not committed fixtures or accepted adopter evidence. The
implementation must regenerate and rerun everything from the committed inputs
at its own exact head.
