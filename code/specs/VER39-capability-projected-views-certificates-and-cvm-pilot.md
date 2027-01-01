# VER39 — Capability-projected partial views, compositional certificates, and `constraint-vm` obligation discharge

| | |
|---|---|
| **Status** | Active pilot specification, 2027-01-01. Implemented and evaluated end-to-end on the `filesystem` / `note-index` 5-package TypeScript + Rust `constraint-vm` slice. |
| **Layer** | Warrant interface capability slicing (`warrant.capabilities`), two-sided anti-Hyrum & CWE test-kit obligations, Warrant-to-`constraint-vm` lowering, and sub-millisecond compositional certificates (`warrant.cert`). |
| **Builds on** | [VER00](VER00-verified-shipping-program.md) (§3 assurance ladder, §8.6.4 attenuated capabilities), [VER04](VER04-warrant-language.md), [VER11](VER11-drat-proofs.md), [VER15a](VER15a-weakness-registry-v2-and-lane-matrices.md), [VER29](VER29-layer-contract-linking.md), [VER32](VER32-proof-interchange-format.md), [VER34](VER34-constraint-vm-smt-solver.md), [VER37](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md), [VER38](VER38-host-capabilities-as-warrant-contracts.md), and [Spec 13](13-capability-security.md). |
| **Amends by extension** | Restores per-package **capability-projected partial interface views** (which [VER37](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md) §13 omitted from VER36), driven by a non-JSON Warrant-native capability manifest (`warrant.capabilities`) alongside `required_capabilities.json` (retained during transition per [VER38](VER38-host-capabilities-as-warrant-contracts.md) H6). Adds a deterministic non-JSON compositional certificate (`warrant.cert`) checked by `*-composition` packages in `< 1 ms`. |

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

---

## 1. Motivation and problem statement

Formal verification and behavioral testing fail to scale across real software ecosystems for three
compounding reasons:

1. **Monolithic state-space explosion ($O(K^M)$):** Running an SMT solver or exhaustive stateful
   fuzzer across an assembled application of $M$ components, each with local state branching factor
   $K$, explodes exponentially in $M$.
2. **Hyrum's Law erosion:** Even when an interface omits a guarantee (such as directory listing
   order, promise settlement order, or error text phrasing), callers silently couple to whatever
   a concrete implementation—or a deterministic hand-written fake—happens to do.
3. **Overbroad interface authority:** Passing a full `FileSystem` object to a caller that only
   needs `readDir` and `readFile` leaves `writeFile` and `removeFile` reachable both in the static
   type system and on the runtime object reference.

This specification closes all three gaps across one vertical architecture:

- **Warrant as a two-sided capability-sliced IDL:** A canonical `.warrant` contract defines ports,
  factory ports, Twig-style refinements, append-only CWE-209-safe numbered error codes, explicit
  behavioral promises (where silence means `UNSPECIFIED`), CWE closure requirements, and abstract
  state invariants.
- **Non-JSON capability & partial-view manifests (`warrant.capabilities`):** Every consumer and
  `*-composition` package declares the exact subset of port operations it requires (`ops`). Code
  generation emits both a **compile-time narrowed interface view** and a **runtime-frozen,
  null-prototype attenuating facade** on which ungranted operations do not exist. Even a
  `*-composition` module receives narrowed views per helper role and MUST explicitly delegate a
  consumer's exact view rather than passing the unattenuated implementation handle.
- **Two-sided verification (`*-test-kit` + `constraint-vm`):**
  - *Upward (against callers):* Shattering doubles randomize and adversarially schedule every
    `UNSPECIFIED` dimension (`readDir` permutations, out-of-order `linearizable` async settlement,
    ambiguous error choice, opaque error text, and solver-generated diverse valid witnesses).
  - *Downward (against implementations):* Conformance vectors, property-based testing ([VER05](VER05-property-engine.md)),
    coverage-guided fuzzing ([VER06](VER06-coverage-guided-fuzz-engine.md)), automated CWE attack
    suites, and compiled [`constraint-vm`](VER34-constraint-vm-smt-solver.md) bytecode obligations
    whose `UNSAT` results are checked in-memory by [`drat-check`](VER11-drat-proofs.md) (and whose
    `SAT` models yield concrete counterexample traces when an invariant fails).
- **Sub-millisecond compositional cutoff (`warrant.cert`):** Once an implementation passes downward
  verification, it seals a canonical ASCII certificate (`warrant-cert v1`) binding the SHA-256
  digests of the contract, projected surface, test kit, implementation tree, coverage evidence,
  CWE dispositions, and `constraint-vm` + `drat-check` proof digests. A `*-composition` package
  verifies compatibility in `< 1 ms` without re-running the implementation's tests or re-solving its
  SMT obligations, collapsing whole-application verification cost from $O(K^M)$ to $O(M \cdot K)$.

---

## 2. Warrant-native capability & partial-view manifest (`warrant.capabilities`)

### 2.1 Coexistence with `required_capabilities.json`

Per [VER38](VER38-host-capabilities-as-warrant-contracts.md) decision H6, every package MUST retain
its schema-valid `required_capabilities.json` until repository-wide base-branch capability gates read
the Warrant-native manifest directly. During this transition, `warrant.capabilities` is the
authoritative source for contract view projection, delegation checking, and composer binding
verification, and a drift check ensures `required_capabilities.json` never grants wider host
authority than `warrant.capabilities`.

### 2.2 Grammar of `warrant.capabilities`

Comments start with `--` and run to end of line. Indentation is two spaces per level; tabs, CR
bytes, trailing spaces, and files exceeding 64 KiB are refused.

```ebnf
capability_doc  = "warrant" IDENT "v2" "profile" "capabilities" NL
                  INDENT package_row role_row host_row { bind_block } { use_block } DEDENT ;

package_row     = "package:" LANE "/" PKG_NAME NL ;
role_row        = "role:" ( "contracts" | "test-kit" | "implementation" | "consumer" | "composition" ) NL ;
host_row        = "host_grants:" ( "none" | grant_list ) NL ;

bind_block      = "bind" "implementation" LANE "/" PKG_NAME NL
                  INDENT
                    "implements:" IDENT NL
                    "issue:" POS_INT NL
                    "reason:" NON_EMPTY_LINE NL
                  DEDENT ;

use_block       = "use" "contract" IDENT NL
                  INDENT { view_decl | delegate_decl } DEDENT ;

view_decl       = "view" TYPE_IDENT "of" "port" TYPE_IDENT NL
                  INDENT "ops:" ident_list NL DEDENT ;

delegate_decl   = "delegate" "view" TYPE_IDENT "of" "port" TYPE_IDENT "to" LANE "/" PKG_NAME NL
                  INDENT "ops:" ident_list NL DEDENT ;

ident_list      = IDENT { "," IDENT } ;
```

### 2.3 Static and runtime enforcement rules

| Code | Rule |
|---|---|
| `W3901` | A `bind implementation` block MUST appear only when `role: composition` ([VER37](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md) R6). Any other role declaring `bind implementation` is refused (`VER39_NOT_A_COMPOSER`). |
| `W3902` | Every `bind implementation` MUST provide a positive integer `issue` and a non-empty `reason` of at least 12 characters ([VER37](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md) D5, R5). |
| `W3903` | Every operation listed in `ops:` MUST exist on the named `port` of the referenced `.warrant` contract, with no duplicates. An empty `ops:` list is refused (`VER39_EMPTY_VIEW`). |
| `W3904` | Every `delegate view V of port P to L/C` in a `composition` manifest MUST match an identical `view V of port P` (`ops` set equal) in consumer `L/C`'s `warrant.capabilities`. Passing a wider view (`delegated_ops ⊃ consumer_ops`) or narrower view (`delegated_ops ⊂ consumer_ops`) is refused (`VER39_VIEW_MISMATCH`). |
| `W3905` | For every declared `view V of port P`, the contracts emitter generates: (1) a static interface `V` containing **only** the declared `ops`, and (2) an attenuator `attenuateTo<V>(full: P): V` returning `Object.freeze(Object.assign(Object.create(null), ...))` binding **only** those methods to `full` behind entry refinement validators. Ungranted operations are `undefined` at runtime, `Object.getPrototypeOf(view) === null`, and `Object.isFrozen(view) === true`. |

---

## 3. Canonical ASCII compositional certificate (`warrant.cert`)

### 3.1 Wire format (`warrant-cert v1`)

JSON is intentionally avoided: key ordering, Unicode escape variations, number precision, and
comment stripping complicate canonical hashing. `warrant.cert` uses a strict, single-pass,
line-framed ASCII record grammar bounded to at most 65,536 bytes and 512 lines (`\n` line endings
only; printable ASCII `0x20..0x7E` only).

```text
warrant-cert v1
subject: <lane>/<impl-package>
contract_id: <warrant-ident>
contract_sha256: <64-lowercase-hex>
surface_sha256: <64-lowercase-hex>
test_kit_sha256: <64-lowercase-hex>
implementation_sha256: <64-lowercase-hex>
init_effects: none
port_ops: <Port.op sorted ASCII space-separated>
bound <Port.op>: <key=value tokens>
evidence unit_vectors: pass count=<int>
evidence pbt_properties: pass trials=<int> seed=<hex>
evidence coverage_fuzz: pass corpus=<int> budget=<int>
evidence line_coverage_bp: <0..10000> floor_bp=<9500..10000>
evidence branch_coverage_bp: <0..10000> floor_bp=<9500..10000>
cwe CWE-<num>: <disposition> suite=<ident> [vectors=<int>] [proof=<proof_id>]
proof <proof_id>: unsat engine=<engine-id> drat_verified=true program_sha256=<64-hex> proof_sha256=<64-hex>
cert_body_sha256: <64-lowercase-hex of UTF-8 bytes from line 1 through newline before cert_body_sha256>
end warrant-cert
```

Allowed CWE `<disposition>` values are closed:
- `closed-by-construction-and-test`
- `closed-by-refinement-and-test`
- `closed-by-proof-and-test`

No `open`, `skipped`, or `exempted` CWE row permits sealing a `warrant-cert v1` certificate unless
an explicit future `exemption` record with issue number and expiry is defined; in `v1`, any
unclosed required CWE fails certificate verification (`VER39_UNCLOSED_CWE`).

### 3.2 Sub-millisecond verification algorithm (`verifyCertificate`)

Given `(certText, contractSpec, composerCapabilities, consumerCapabilitiesMap, expectedDigests)`,
`verifyCertificate` executes in $O(|L|)$ time with zero test execution and zero SMT solving:

1. **Framing & Digest Integrity:** Verify byte cap (`<= 65536`), LF-only printable ASCII, opening
   line `warrant-cert v1`, closing line `end warrant-cert`, and recompute SHA-256 over all lines
   preceding `cert_body_sha256:`. Mismatch fails with `VER39_CERT_TAMPERED`.
2. **Identity & Input Pinning:** Confirm `subject` matches a `bind implementation` block in
   `composerCapabilities` (whose `role` MUST be `composition`), and confirm `contract_sha256`,
   `surface_sha256`, `test_kit_sha256`, and `implementation_sha256` equal `expectedDigests`. Any
   drift fails with `VER39_DIGEST_DRIFT`.
3. **Zero Ambient Initialization:** Require `init_effects: none` (`VER39_IMPURE_INIT`).
4. **Capability-Slice Coverage & Delegation Soundness:** Verify that every operation in every
   `view` and `delegate view` of `composerCapabilities` appears in `port_ops`, and that every
   `delegate view` equals the target consumer's declared `view` (`W3904`).
5. **Assurance Ladder & Coverage Gates:** Require `unit_vectors: pass` (`count >= 1`),
   `pbt_properties: pass` (`trials >= 100`), `coverage_fuzz: pass` (`budget >= 64`),
   `line_coverage_bp >= floor_bp >= 9500`, and `branch_coverage_bp >= floor_bp >= 9500`.
6. **Complete CWE & Proof Closure:** Every CWE required by `contractSpec` MUST appear with an
   admitted closed disposition. Every row with `closed-by-proof-and-test` MUST name a `proof <id>`
   present in the certificate with status `unsat`, `drat_verified=true`, and 64-hex
   `program_sha256` and `proof_sha256` digests.

The verifier may reuse an immutable, digest-checked parse for byte-identical certificate text.
It still checks the current binding, expected digests, capability views, evidence, and proof
requirements on every call. Verification of a different certificate always checks its body digest.

---

### 3.3 Issuance and evidence scope

The pilot issues a certificate only after the Node conformance and coverage
checks pass and the Rust harness independently verifies each model proof.
The issuer derives the unit, property, fuzz, and CWE counts from the
test run. Its source inputs and the audited body pin are checked on replay.
The pilot omits optional `bound` rows. The certificate records observed
coverage and checked model obligations, and the benchmark reports measured
latency separately.

## 4. `constraint-vm` hardening and Warrant obligation lowering

### 4.1 Prototype soundness & completeness fixes required before pilot sealing

Before `constraint-vm` seals any `warrant.cert` proof record, the following defects in the Rust
`constraint-*` workspace MUST be fixed with regression tests seen to fail without the fix:

1. **`QF_Bool` equality, disequality, ITE, and undeclared variables (`constraint-engine`):**
   Lower Boolean `Eq`, n-ary `NEq` (`distinct`), and `Ite` into Tseitin CNF instead of returning
   `Unsupported`; invoke `infer_sort` prior to `solve_sat()` so undeclared variables fail sort
   checking rather than silently solving as `Sat`; forbid `declare_var` from overwriting an
   existing variable's sort.
2. **Function declarations and builder validation (`constraint-vm`):** Keep `DeclareFn` signatures
   in a dedicated function table rather than inserting `Sort::Uninterpreted("fn:...")` into
   `sort_env` (which previously poisoned `unsupported_sort_in_env()` and forced every subsequent
   `CheckSat` to `Unknown`); support fallible `ProgramBuilder::try_build()` and validate programs
   at the one-shot solver entry points; clear options on `reset()`.
3. **Core sort inference and NNF (`constraint-core`):** Type-check `idx` and `val` in `Select` and
   `Store`; restrict `Mul` to numeric/bit-vector sorts (`Int`, `Real`, `BitVec`); push `Not`
   through `Forall` and `Exists` in `to_nnf`.
4. **Instruction parser safety and round-trip (`constraint-instructions`):** Return structured parse
   errors instead of panicking on `(/ n 0)` or `(/ i128::MIN -1)`; enforce a maximum S-expression
   nesting depth of 128 (CWE-674); preserve `Real` values with denominator `1` across format/parse
   round-trips; evaluate 0-variable ground linear atoms in `LiaTactic` (`(= x (+ x 1))` -> `Unsat`).

### 4.2 Bounded models for `filesystem`

The pilot supplies three hand-written `QF_BV` and `QF_Bool` models to `constraint-vm`.
Its integration test checks each `UNSAT` certificate with `drat-check` and binds the
program and proof digests to the shipped certificate.

1. `qfbv_overwrite_quota_conservation` models 16-bit byte and entry counts.
   It checks consistency with quota guards assumed in the model, entry count on
   overwrite, and byte conservation for all bounded old and new sizes. A separate mutant model
   produces a `SAT` example for an overwrite that omits credit for the old file.
2. `qfbv_rollback_atomicity` checks the rejected branch of a modeled transition
   that selects the old byte count, entry count, and file size on rejection.
3. `qfbool_error_code_exclusivity` checks an abstract `writeFile` guard cascade
   for totality, success under rejection, and every pairwise outcome overlap.

These proof records certify the submitted formulas. The pilot uses independent
conformance and CWE regression tests for the TypeScript implementation's
quota closure. The composer pins the reviewed certificate body digest from version
control, so the self-checksum alone does not authorize replacement evidence.

---

## 5. Pilot package topology and acceptance experiments

### 5.1 Five-package TypeScript pilot (`code/packages/typescript/`)

| Package | Role | Capability View / Authority |
|---|---|---|
| `filesystem-contracts` | `*-contracts` | Full `FileSystem`, `FileSystemFactory`, refinements (`EntryName`, `PortablePath`, `QuotaBytes`, `QuotaEntries`), `FileSystemError` (`1..10`), projected views (`FileSystemReadView`, `FileSystemWriteSeedView`, `FileSystemSeedView`), and frozen null-prototype attenuators. |
| `filesystem-test-kit` | `*-test-kit` | Shattering doubles (`readDir` order schedules, out-of-order `linearizable` async settlement, witness diversity), composer shatter shim, downward `registerConformance`, 5-class CWE attack suite (`CWE-22`, `CWE-176`, `CWE-209`, `CWE-400`, `CWE-1321`), and `warrant.cert` verifier/issuer. |
| `filesystem-memory-implementation` | `*-<variant>-implementation` | `Map`-backed in-memory store behind `createMemoryFileSystemFactory()` only; `>=95%` line & branch coverage; seals `filesystem-memory-implementation.warrant.cert`. |
| `note-index` | consumer | Declares `note-index` `warrant.capabilities` (`FileSystemReadView`: `readDir`, `readFile` only); extracts Markdown `# Title` lines and returns sorted titles; zero dependency edge to `filesystem-memory-implementation`. |
| `note-index-composition` | `*-composition` | Declares `note-index-composition` `warrant.capabilities` (justified binding to `filesystem-memory-implementation`); verifies `filesystem-memory-implementation.warrant.cert` in `< 1 ms`; seeds notes via `FileSystemWriteSeedView`; delegates attenuated `FileSystemReadView` to `note-index`. |

### 5.2 Mandatory acceptance & negative-control experiments (`E1–E5`)

- **E1 (Anti-Hyrum Shattering):**
  - *Negative control 1a (ordering reliance):* A caller omitting `.sort()` on `readDir`-derived titles fails deterministically under mandatory `reverse_lex` / `hash_rotate` schedules with printed seed and replay recipe.
  - *Negative control 1b (async settlement reliance):* A caller issuing unawaited `writeFile` concurrent with `readFile` fails deterministically under the `latest_first` linearizable schedule.
  - *Positive control:* `note-index` passes all mandatory schedules and 64 seeded random schedules.
- **E2 (Capability-Projected Partial Views):**
  - Static TypeScript check (`@ts-expect-error` / `tsc --noEmit`) confirms `writeFile`, `makeDir`, `removeFile`, and `stat` do not exist on `FileSystemReadView`.
  - Runtime inspection confirms `Object.keys(readView)` is `["readDir", "readFile"]`, `Object.getPrototypeOf(readView) === null`, `Object.isFrozen(readView) === true`, and `(readView as Record<string, unknown>)["writeFile"] === undefined`.
- **E3 (CWE & `constraint-vm` Mutant Killing + Proof Verification):**
  - The downward CWE suite rejects all four implementation mutants and accepts the baseline implementation across all five CWE classes. Separately, the VM produces a `SAT` witness for the modeled overwrite mutant `m4` and `drat-check` verifies the three `UNSAT` proofs for the bounded models.
- **E4 (Compositional Certificate Cutoff & Tamper Rejection):**
  - Measure wall-clock time of full downward verification vs. `verifyCertificate` (`< 1 ms`). Record timings separately for repeated certificate text and for verification that reparses and rehashes the body. Verify deterministic rejection on 4 tampered certificates (corrupted `implementation_sha256`, stale `contract_sha256`, unclosed `CWE-1321` row, and widened consumer delegation view).
- **E5 (Cross-Language Solver Portability Baseline):**
  - Replay the exported DIMACS CNF obligations across in-repo CDCL SAT engines (`rust/cdcl-sat`, `typescript/sat-solver`, `go/sat-solver`, `python/sat-solver`, `dart/sat-solver`) alongside `constraint-vm` + `drat-check` to establish cross-language equivalence and baseline latency.
