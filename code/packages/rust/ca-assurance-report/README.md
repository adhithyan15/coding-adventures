# coding_adventures_ca_assurance_report

Assurance report generator and weakness registry evaluator for the verified shipping program ([VER01](../../../specs/VER01-assurance-report.md), [VER15](../../../specs/VER15-weakness-registry.md), [VER26 Step 28](../../../specs/VER26-ct-compare-pilot.md)).

## Features

- **Weakness Registry Evaluation:** Exhaustively evaluates package sources against `weakness-registry-v1.json` (24 CWE classes).
- **Weakness Matrix Closure:** Validates that each row is closed as `excluded`, `discharged`, or `exemption`. Prohibits open rows.
- **Computed Exemptions:** Automatically derives unapproved exemptions (e.g. CWE-208 timing gate-level floor) when proof floors are not reached.
- **Refusal-only source-equivalence anchors (VER-P047):** A fully public operation with no declared `steps` bound may use an exact `source-equivalence` proof-manifest row only when the real Rust-subset/WIR frontend refuses its bound public export. The supported target is Cargo's default `src/lib.rs`; the checker parses bounded `Cargo.toml` bytes with the Rust `toml` crate and rejects custom library targets, disabled auto-discovery, conditional or unknown item attributes, and root macro invocations. Producer and checker hash and probe one bounded, symlink-free `src/**/*.rs` snapshot. `--check` replays that isolated export attempt against the current source/spec pins and reviewed `proofs_not_live` opt-in. The entry remains `not-live`, never supplies a proof block, cannot discharge a weakness, and cannot make E5 pass.
- **Missing cost-bound coverage (VER-P048):** For an actual nonempty Warrant module with missing `steps` bounds, the profile may say CWE-407 `applicable`; the reporter derives unapproved, evidence-empty CWE-400 and CWE-407 exemptions with stable missing-bound ids and exact uncovered operations. Partial proof coverage cannot discharge CWE-400. Profile authors cannot declare or approve the exemptions, and source-equivalence or finite-domain proofs never count as cost bounds.
- **CWE-208 for packages with no secret:** when the Warrant document labels every operand of every operation `public` and the proof manifest holds no constant-time obligation, CWE-208 is recorded as "not applicable: no secret operands" (`EXEMPT-CWE-208-NO-SECRET-OPERANDS`, backed by the derived attestation `warrant-spec::all-operands-public`) instead of an open row. Any secret label keeps the old fail-closed rows, and `--check` re-derives both facts from the spec and the proof manifest ([VER04h](../../../specs/VER04h-warrant-derived-evidence.md) section 9, item 20).
- **Audit profiles are data (`assurance-profile.json`):** the wording of the static rows (CWE-326/327/407) and what kind of package this is (`transform` or `decompressor`) live in a file beside the package's `Cargo.toml`, not in this crate (VER04h section 9 item 22). A new adopter adds that file and edits no Rust here. The file is hash-bound into the report as `profile_sha256`; `--check` refuses a missing or edited file, an unknown key, a declared exclusion the evidence contradicts, and re-derives the weakness matrix (reason text included) from the evidence and the file. `--profile NAME` and `--profile-kind transform|decompressor` are optional pins that must equal the file's `name` and `kind` (a BUILD line pins the kind so the file's author cannot flip it and regenerate). The profile file is read through symlinks, which is acceptable because `profile_sha256` binds the content read. CWE-409 (decompression bomb) is excluded only for a `transform` profile whose document declares no `output` bound row; otherwise it is discharged from the document's `output`/`heap` rows and their generated `output-bound` suites, or the report is not generated.
- **Rung Assessment:** Honors non-live rungs (e.g. E2 simulated host) by reporting them as `"not-live"`, never `"pass"`.
- **Tamper-Evident Verification:** Standalone `--check` command validates report integrity fail-closed.
- **Evidence-derived claims (VER04h):** every number, label, certificate digest and context flag is read from `evidence/*-manifest.json` written by the runs that produced it; `--check` cross-checks the report against them and fails closed on unknown ids, count/label drift, bad certificate hashes, uncovered Warrant claims and stale manifests.
- **Mixed Warrant monitor reconciliation (VER04k D005b1):** when a checked v1 spec contains both postconditions and heap/output observation bounds, the loader requires typed per-test/per-operation telemetry, derives each roster from checked applied calls, validates the monitor counters and failure notes, and preserves the validated values under `operation_observations` for `--check` reconciliation. A declared feature with zero events must carry explicit zero counters; null `max_peak` means no finalized measurement, while numeric zero means an observed zero-byte peak. Single-feature and no-feature reports keep their existing shape. The CLI writer refuses output above the `--check` 16 MiB input limit, including amplification from repeated escaped IDs. These diagnostic monitors do not add proof obligations, case totals, or assurance strength.
- **By-value state-role witnesses (VER04m E8a / D005b2):** a checked v1 `evidence.bindings` role enables typed, per-positive-test operation observations joined to the exact Warrant spec, source-tree digest and raw binding digest. `--generate` derives the ordered role summaries (`closure: evidenced|open` or `init: evidenced|not-stated`); `--check` rebuilds the role plan, roster, counter equations and summary from those inputs and refuses mismatches. A closure witness is limited to its selected source row, and an initializer witness to its named example; when an initializer argument is present, its ground configuration is also pinned. Open or not-stated summaries remain visible. These diagnostics do not establish hidden-state coverage, implementation correctness, subject strength or a compiled proof; adopter obligations and production refinement remain separate gates.
- **Validated host-run snapshots (VER04m E8b / D171a):** `validate_host_snapshot` accepts one caller-identified, bounded set of exact Warrant, raw bindings, `warrant-src-v1` frame and test-manifest bytes. It reuses the generated suite's checked registration plan and requires the complete ordered ID/kind/claim/operation roster before returning points or B1/B2 diagnostics; raw selector fields are checked too, and negative-control rows require exact source-planned fault/target metadata. Host consistency checks reject passing parents contradicted by closure/init counters; D178 reuses that same predicate in the full loader and report verifier. Active profiles retain explicit empty rosters, and legacy snapshots without enough bindings to reconstruct registrations return `NoRoles` with no validated point view. The caller supplies a lexical identity `rust/<package-directory>` whose `-` to `_` spelling must equal `evidence.bindings`' package name; this API does not resolve Cargo aliases. The returned SHA-256 fingerprint identifies those bytes but does not authenticate execution; this API does not load proof/profile/effect/catalogue sidecars, publish assurance strength, or replace the full `Evidence::load` / `--check` path. Filesystem adapters must use bounded no-symlink/reparse reads before supplying snapshots.

- **Full-report B2 parent consistency (VER04m E8b / VOS-D178):** `Evidence::load` applies the same producer-consistency check as `validate_host_snapshot` after role identity and counter validation, and `verify_evidence` repeats it against its public `Evidence` input before accepting report equality. Contradictory passing parents are rejected; genuine failures remain visible, a unary `A=C=1,D=0` initializer remains `not-stated`, and roleless report fields stay absent. This catches inconsistent recorded data and does not authenticate that a manifest was executed.
- **Zero-argument initializer witness (VER04m E8a / D167):** a direct `init() -> S` may use an exact selected example `M(init()) == true`; the manifest carries an explicit no-argument marker and no configuration identity. Attempt, completion, and admission counters reflect execution even when the parent fails, but only a passing parent with all three counts equal to one derives `init: evidenced`. False-model and panic cases remain visible as `not-stated`. This is a bounded witness for that example, not compiled-configuration or universal configuration evidence.
- **Model lemma rows (VER04m E18/V9):** source-classified, no-operation model claims are reconciled by exact id, kind, claim, and empty operation in the report. Their cases and verdict remain visible as diagnostics, but they do not enter subject suite coverage, strength, or citations; by-value closure and initialization remain separate gates.
- **VER13 assumption catalogue (0.2.0):** every assumption a report states is an id of
  [`code/assumptions/catalogue-v1.json`](../../../assumptions/catalogue-v1.json). The report pins the
  catalogue, `evidence-kinds.json` and `non-claims.json` by SHA-256 in its `catalogue` object, and `--check`
  enforces the [VER13 section 6](../../../specs/VER13-assumption-catalogue.md) rules AC-1..AC-14 (see below).
- **Hardware claim rows (VER18 section 8.8, #20808):** `--check-hw-claims <manifest>` reads a manifest of hardware proof results (`ingot4-proofs`' `evidence/hw-claims.json`, one claim row per receipt row) and holds every row to the VER31 ladder: `enumerated` over a full domain is `exhaustive`, a restricted enumeration `tested`, `sat-drat` and `induction(k)` rows `checked` (a DRAT certificate accepted by our own `drat-check`, over our own encoder: never `proved`), `bmc(N)` `bounded(N)`; a row that cites others ranks no higher than its weakest cited row. It **recomputes every rung** and refuses a manifest whose stated rung or method differs, any row that spells the strongest word, a certificate-backed row that omits `tcb.drat.checker-correct` or `tcb.bitblast.encoding-correct`, an unknown field, and an assumption id that is in neither `catalogue-v1.json` nor the **unsigned** proposal `code/assumptions/ingot4-ids.proposed.json`. Ids that only the proposal names are reported on each row as open and unsigned and can never be discharged; signing them is the owner's step. It also **reads the receipt files the caller pins** with `--receipts` (`hardware_receipts`: an independent strict parser; SHA-256, row-for-row equality with the receipt line, one spelling of a number): the manifest's own receipt list must equal the pinned list exactly and every row of every pinned receipt must appear, so a manifest can neither point at a file no proof run regenerates nor leave a receipt out. It requires a kind to use its method (`bmc` iff `bounded(N)`), a superset of the VER18 9.3 minimum assumptions, a closed citation set (base with step and one reset, all of the row's own module), and takes the trust files from one root: `--repo-root`, `--package-dir` and `--receipts` are all **required** (nothing is discovered from the working directory or the manifest), the root must be strictly above the package, and a catalogue or proposal in or below the package, a symlink, reparse point or special file is refused. The caller must keep the trusted checkout stable throughout the gate. The reader checks descendant directories and opens the leaf without following a link on Unix and Windows. The module is `hardware`; **it re-runs no proof**. Its result holds only for receipt files that the chip client's `check` and `check-cpu` regenerated byte for byte in the same run: a release gate runs `check`, `check-cpu`, `check-evidence` and then this reader with the same two receipt names (see the `ingot4-proofs` README and VER18 section 14.6). The signed catalogue, the bucket file and every existing report are untouched.
- **Zero Third-Party Dependencies:** Implemented exclusively with standard library Rust (`std`).

## How assumptions are derived and checked

A proof label is an assume-guarantee statement, so a label is only as honest as
its assumption list. The generator writes no assumption literal: for each claim
it takes every catalogue entry whose `applies_to` matches the claim's label,
claim kinds (functional / constant-time / bound, read from the evidence) and
package, and closes the set over `depends_on`, `refines` and `refined_by`.
Entries about the weakness matrix, capability evidence and verdict go in the
report-level `assumptions` list, and each computed exemption lists the ids it
derives from (VER13 section 3.9). For ct-compare that turns the four legacy
strings into 53 ids per claim: the list grows before it shrinks.

`--check` re-derives all of it and fails closed with a stable diagnostic:

| Rule | Diagnostic | Fails when |
|---|---|---|
| AC-14 | `CatalogueDrift` / `MalformedCatalogue` | the pin differs from the files on disk / a file is missing, oversized or malformed |
| AC-1 | `UnknownAssumption` | an id is not a catalogue id (an alias is not an id), or is listed twice |
| AC-11 | `StaleAttestation` | an `unverified::` alias whose entry is no longer `attested` |
| AC-2 | `EmptyAssumptions` | a proved-family label lists nothing |
| AC-7 | `StackMismatch` | a discharge is for another stack, or the stack is unknown |
| AC-8 | `FloorDischarged` | a floor / declared / physical entry is discharged |
| AC-6 | `PartialUmbrella` | an umbrella is discharged while a refinement is not |
| AC-3 | `UnevidencedDischarge` | a discharge lacks passing evidence of a kind the entry accepts |
| AC-9 | `PinMismatch` | per-run evidence without the same pinned build tuple |
| AC-4 | `SilentlyDroppedAssumption` | an applicable or reachable entry is not listed |
| AC-5 | `LabelOutranksAssumptions` | a `proved-to-L` label with undischarged entries above `L` |
| AC-12 | `NonClaimReported` | a declared non-claim (`non-claims.json`) is shown as proved |
| AC-13 | `ExemptionAssumptionMismatch` | an exemption's list differs from its derivation |
| AC-10 | `UnusedAssumption` | (warning; error with `--strict`) an entry naming the package matches nothing |

The catalogue directory is found by walking up from the package directory. Inputs
are size-capped while reading (catalogue 1 MiB, evidence kinds 256 KiB,
non-claims 64 KiB). Every rule has a falsification test in
`tests/test_assumptions.rs`.

## Lane artifact loader (WD-004b1) and lane rungs (WD-004b2)

`lane_loader` is the safe loader for the per-lane evidence of VER04i section 8.2
(`warrant-lane-evidence-v1` manifests, the consumer registry and the
`domain-labels.json` sidecar). `lane_report` puts its result in the package
report and the CLI (VER04i section 8.3). The legacy Rust loader that `--check`
and `--generate` use for the Rust manifests is unchanged.

```rust
use coding_adventures_ca_assurance_report::lane_loader::load_lane;

let lane = load_lane(repo_root, "python/ct-compare")?;
print!("{}", lane.render_readiness());
```

What a successful `load_lane` means, and only this: every registered file opened
as a bounded regular file inside the repository (symbolic links refused); the
spec, corpus, TFV and binding file match the manifest's recorded SHA-256;
the manifest joins the corpus (ids, counts, stream digests, controls); the labels
sidecar is internally consistent and binds this manifest (the digest ignores
`toolchain.version`, keeps `toolchain.name`); the runner is `warrant-corpus`;
each BUILD file mentions the manifest and the sabotage step; and `source_sha256`
and `runner.src_sha256` equal the digests recomputed from the source tree and the
runner tree (per-lane rules, a link-refusing walk).

What it does **not** establish, and prints every time: toolchain authenticity,
that any build ran, and the sandbox. `release_ready` is always `false` (sandbox
`absent`: no lane arms a runtime jail yet). Failures carry a code (`path`,
`symlink`, `too-large`, `digest`, `join`, `labels`, `build-routing`,
`source-tree`, `stale-source`, `stale-runner`, ...).

### In the report

A Rust package's `assurance_report.json` has a required `lanes` array: one rung
per lane the consumer registry lists (`go`, `python`, `typescript`), `live` only
when the loader passed every named check, `planned`, or `absent` (no registry row
for `<lane>/<name>`, which is every package but `ct-compare` today). Lane rungs
come from the registry and the loader only; they never read or change the Rust
proof, effect or verdict evidence. `--check` re-derives them and fails with
`LaneMismatch`, `LabelOverclaim` or `StaleEvidence`.

### `--check-lane`

```bash
# Load a lane and print its readiness (exit 1 if an active lane fails to load)
cargo run -p coding_adventures_ca_assurance_report -- --check-lane python/ct-compare --repo-root ../../../..

# Also exit 1 when the lane is absent or only planned: what the lanes' BUILD files use
cargo run -p coding_adventures_ca_assurance_report -- --check-lane python/ct-compare --repo-root ../../../.. --require-active
```

## Bricks in the hardware evidence (ING05 K1b)

A chip manifest may cite brick claims. The chip's receipt holds `brick-cite` lines, the brick's receipt
(chip token `brick`) holds the rows and a `brick-claim` line, and the manifest lists the cites in an
optional `brick_cites` array, each labelled **pinned** (the chip's `check` verified the lock and the
`claim-sha`) or **re-run** (its `check --deep` also regenerated the cited claims). The reader
re-derives every claim from the receipt text and prints

```text
brick-cite mod3-counter v1 params states=3 | label re-run (claimed) | tested | relies 5/5
brick-cite ripple-adder v1 params width=4 | label pinned (claimed) | exhaustive | relies 2/2
brick citations: pinned 1, re-run 1
```

The `label` is the chip client's own statement: **the report cannot verify it**, so it prints
`(claimed)`. A citation must rely on at least what its kind needs (comb: the miter row; seq: a reset
row, a functional step row, every invariant base and step) and on every row those rows cite;
`relies n/m` says how many of the claim's rows it relies on. In a manifest, `version` is the string
`"v<N>"` and each entry has a `requires` count. This reader checks the receipts and the manifest; it does
**not** check that the chip's netlist contains a module with the cited `module-sha`, which is the chip's
own `check` (K1a and K3). A brick receipt is admitted only through a citation. See `tests/fixtures/brick_cite/` and VER18 8.8.1.

## Usage

```bash
# Generate assurance report for a package
cargo run -p coding_adventures_ca_assurance_report -- --package-dir ../ct-compare --generate

# (needs <package>/evidence/{test,proof,bench}-manifest.json from the package BUILD)

# Verify an existing assurance report (also cross-checks the evidence manifests
# and runs the VER13 assumption rules against code/assumptions/)
cargo run -p coding_adventures_ca_assurance_report -- --check ../ct-compare/assurance_report.json --allow-unverified

# ...and fail on unused catalogue entries (AC-10) instead of warning
cargo run -p coding_adventures_ca_assurance_report -- --check ../ct-compare/assurance_report.json --allow-unverified --strict
```

```bash
# Check a hardware claim manifest (VER18 8.8); prints one line per row, then the rung counts and the unsigned ids.
# All three of --repo-root, --package-dir and --receipts are required. --receipts pins the receipt files (relative
# to --package-dir); they must be the files `ingot4-proofs check` and `check-cpu` just regenerated. This command
# re-runs no proof, so on its own it says only that the manifest matches those files.
cargo run -p coding_adventures_ca_assurance_report -- --check-hw-claims ../../../programs/rust/ingot4-proofs/evidence/hw-claims.json \
  --repo-root ../../../.. --package-dir ../../../programs/rust/ingot4-proofs \
  --receipts receipts/blocks.txt,receipts/cpu.txt
```

After any edit to `code/assumptions/*.json`, regenerate every report with
`--generate` (keeping its `--commit` and `--profile`); `--check` and the CI step
`python3 code/scripts/assumption_catalogue.py` fail on a stale pin.
