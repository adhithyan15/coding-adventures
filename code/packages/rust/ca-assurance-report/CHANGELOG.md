# Changelog

## Unreleased

- **A property's `/miter` row must be `sat-drat` (ING05 B5 review, #21581).** A comb brick claim
  now refuses a `<P>/<property>/miter` row of any other method, as it already did for
  `<P>/miter`, so an enumeration row cannot stand in for the SAT proof. Mirrors `hw-proof`.

- **Every property of a comb brick is required (ING05 B5, #21581).** A comb brick claim now requires every `<P>/.../miter` and `<P>/.../exhaustive` row, so a
  second property of one module (`<P>/disjoint/miter`, ING05 B5) is inside `requires` and
  `claim-sha`.

- **Proposal count after ING05 B9 (#21584).** `test_hardware.rs` now expects 14 proposed ids:
  `gate.reset.recovery-removal-met` (floor, bucket `a`) was added to
  `code/assumptions/ingot4-ids.proposed.json`. Test only.

- **Contract Warrant documents (#22593).** The reporter accepts the same two document paths per
  package as `EvidenceBindingFile::validate_paths`, through the shared `is_package_spec_path`:
  `code/specs/<p>.warrant` and `code/specs/contracts/<p>/<p>.warrant`. `Evidence::load` requires the
  manifests to name exactly the `spec` line of `evidence.bindings` (without bindings, the top-level
  file only); `validate_host_snapshot` accepts either shape for its caller-trusted path. The package
  id for lane lookup now comes from the package directory name, not from stripping the spec path.
  `effect_certificate.json` regenerated (only `source_digest`).
- **Proposal count after A5.** `test_hardware.rs` now expects 13 proposed ids: A5 (#22228,
  #22658) added `tcb.hw-proof.boundary-check-correct` to `code/assumptions/ingot4-ids.proposed.json`,
  and the test also checks that id's bucket (`c`) and that it is not a floor. That change did not
  run this crate's tests, because the build tool does not count the proposal file as one of this
  crate's inputs (#22678), so main carried the stale count of 12. Test only.

- **Bricks in the hardware evidence reader (ING05 K1b).** `hardware_receipts` reads the brick trailer
  words (`brick <name> v<N> params <p> contract <sha256|->`, after `kind bounded cites`), the
  `brick-claim` line and the `brick-cite` line, with code written separately from `hw-proof`'s
  (`parse_receipt_full`, `parse_brick_claim`, `parse_brick_cite`); `parse_receipt` still returns the
  rows only and refuses a receipt that holds brick lines instead of dropping them. The trailer `kind`
  is now checked against the known kinds (and `block`, for brick rows only).
  **Manifest-chip rule amended:** a pinned receipt of chip token `brick` is admitted only when a
  `brick-cite` of the chip's own receipts reaches it, and only the rows the citations rely on enter the
  manifest; each claim is re-derived (`claim-sha` recomputed, required obligations checked, module
  digest compared). **Pinned and re-run (VER18 8.8.1):** the manifest has an optional `brick_cites`
  array whose entries are labelled `pinned` or `re-run`; `HwReport::brick_cites` and `render` show
  both, with the rung of the weakest relied row. A manifest without `brick_cites` (the Ingot-4 ones)
  is read and printed exactly as before. New `tests/test_brick_cites.rs` and the fixture
  `tests/fixtures/brick_cite/` (written by `hw-proof`; a shared damage corpus checks that both parsers
  accept exactly the same lines). `test_hardware.rs` expects 12 proposed ids (three added for ING05).
  `effect_certificate.json` regenerated (only `source_digest`).

- **Brick review round 2 (ING05 K1b).** A citation's `relies` must include the kind's minimum
  (comb: the miter; seq: a reset row, a functional step row, every invariant base and step) and is closed
  under row cites. The manifest's `brick_cites` entry now has `version` as the string `"v<N>"` (a JSON
  number would also read as `1.0` or `1e0`), `requires` (the rows the claim lists), one id per `relies`
  element (at most 64, checked before any join) and no unknown key. The report prints
  `brick-cite <name> v<N> params <p> | label <x> (claimed) | <rung> | relies <n>/<m>`: the label is the
  chip client's statement and the report cannot verify it. Forbidden words in `params` are refused in
  the receipt reader and in `brick_cites`; a base and its step pair by exact id; a step row cites each
  base and its step; a block `miter` is the functional row of a `seq` brick only if `sat-drat`;
  `bounded` goes with the kind `bmc` and its label (`N >= 1`). Caps: 256 pinned receipts, 4 MiB per
  receipt. `differs()` and the receipt-list error echo at most 160 printable characters. One isolating
  test per refusal (each proved by deleting its check; every one killed), the vacuous asserts fixed, an
  Ingot-4 render golden file (`tests/fixtures/brick_cite/ingot4-render.txt`, equal to the text the merge
  base prints), and the shared damage corpus extended as in `hw-proof`'s changelog. `effect_certificate.json`
  regenerated.

- **Brick review round (ING05 K1b).** The row reader applies the same value grammar per head field as
  `hw-proof`'s (ids, digests, numbers, `domain`, `iface` shape, `collapsed`, `control`, the exact
  labels, at most 256 cites) and the `chip`, `budget` and `enum-bits` lines; the damage corpus now
  covers every word of five whole rows. A chip receipt may not hold a `gate/brick/` row; brick ids have
  at most 16 non-empty segments; `brick-cite` lines are strictly ascending; one brick key may not be
  claimed in two pinned receipts; `claim-sha` is over `brick-claim-sha 1`, the kind and the rows; a
  step row must cite every invariant base; a citation's `relies` must be closed under row cites. One negative test per refusal of `cross_check`, each
  confirmed to fail when its check is removed. Formatting-only churn in files this slice does not
  change was reverted.
- The hardware evidence reader checks input directories below the pinned roots and opens leaf files without following links on Unix and Windows. The gate requires a stable, trusted checkout.
- On Unix the leaf open uses `std::fs::OpenOptions` with `libc::O_NOFOLLOW | libc::O_NONBLOCK` (the standard library adds `O_CLOEXEC`) instead of `rustix`. The behaviour is the same, and `libc` is already on the repository's approved Rust dependency list, whereas `rustix` is not; the third-party dependency policy refused the new name. The capability analyzer counts any `libc::` path as foreign-function use, so `required_capabilities.json` declares `ffi:call` with target `libc` (only the two flag constants are read; no foreign function is called), and `src/capabilities.rs` and the effect certificate are regenerated.

- **Windows build: `read_regular` is imported only on unix (#20808).** `tests/test_hardware_files.rs` calls `read_regular` directly only from the unix link tests (`mod links`), so on `build (windows-2025)` the shared import was unused and clippy's `-D warnings` stopped the build. The import is now `#[cfg(unix)]`. Checked with `cargo clippy --all-targets --target x86_64-pc-windows-gnu -- -D warnings`.
- **Hardware claims: the upper-case-hash test reads the hash from the manifest (#20808).** `the_manifest_header_is_checked` hard-coded the first four hex digits of `receipts/blocks.txt`'s SHA-256 (`6ccf`), so it went stale (the manifest was accepted) when that receipt was regenerated on main. It now finds the first receipt hash in the committed manifest and upper-cases all 64 digits, after asserting that the hash has a lower-case letter to change. `effect_certificate.json` regenerated (only `source_digest`).
- **Hardware claims: the caller pins the receipts and the trust root (#20808, second security review).** `--check-hw-claims` re-runs no proof; its result holds only for receipt files that the chip client's `check` and `check-cpu` regenerated in the same run, and the reader let the checked side choose around that. **Breaking for callers of this mode:** `--repo-root`, `--package-dir` and the new `--receipts <file,file,...>` are all required (usage error, exit 2, without them); the library entry point is `check_hw_claims_at(root, package, manifest, receipts)`; `check_hw_claims_file` and `find_root` are removed. (H-1) The manifest no longer chooses its receipt files: only the pinned files are opened, the manifest's `receipts` list must equal the pinned list exactly (names, order, count) and its rows must be every row of every pinned receipt, so a manifest pointing at a sibling `receipts/blocks-v2.txt` with a row edited to `domain full` (probe n02, which raised `tested` to `exhaustive`) or listing one receipt and dropping the other's rows (n05) is refused; `cross_check` takes the pinned `(name, text)` pairs. (M-1) No default trust root: the root used to fall back to the nearest catalogue above the working directory, so a package shipping its own `code/assumptions` was its own root when the reader ran inside it (probe pkg-n06); the root must now be a strict ancestor of the package (`root == package` refused), which also makes the shadow scan include the package directory in every accepted call. (L-1) The catalogue, evidence-kinds and non-claims files were read through the link-following, blocking `read_capped` and only looked at afterwards; a hardware-only `load_trust_files` reads all four trust files with `read_regular` (path check, non-blocking open, handle check, capped read) and parses from those bytes, so a link to a FIFO is refused at once instead of hanging the reader. `CatalogueSet::load_from_root` and its package-mode callers are unchanged. (L-2) Receipt numbers have one spelling, the emitter's (`plain_number`: digits, no sign, no leading zero except `0`); `+5`, `007` and `01` were accepted by `u64::parse`; a `k` or `bounded` past `u32` is refused instead of being read as absent. The `O_NONBLOCK` constant is defined exactly where it is used (no dead constant on a BSD target of an excluded architecture). `tests/test_hardware_files.rs` (32 tests) runs each probe through the library and through the built binary with the BUILD line's flags, the binary under a 30 s deadline; each fix was reverted in turn and its tests fail. Measured with `-C instrument-coverage -Z coverage-options=branch`: `hardware.rs` 99.0% lines / 96.8% branches, `hardware_receipts.rs` 99.7% / 97.4%. `effect_certificate.json` regenerated (only `source_digest`).
- **Hardware claims: FIFO immunity, measured coverage, a flaky test fixed (#20808).** `read_regular` still refuses a symlink or special file by `symlink_metadata` before any `open`, and now also opens with `O_NONBLOCK` (unix, known platforms only, no new dependency), so a path swapped for a FIFO between the check and the open cannot block the reader: the handle's own metadata refuses it. Without both defences the FIFO test hangs; with the path check removed the three link tests fail in 0.35 s. `tests/test_hardware_files.rs` scratch directories carry a counter (two tests shared the names `link-manifest` and `link-proposal` and failed now and then on parallel threads). New tests: each `cross_check` row disagreement (cites, proof block, SAT enumeration, `exhaustive.domain`, label, induction depth, duplicate receipt), receipt header corners, a cited row of another chip, a restricted domain that is not a token, a receipt entry that is not a token, `HwError` display, a missing manifest file. The unreachable `else` of the rank loop is a plain index lookup (the citations are resolved just above). Measured with `-C instrument-coverage -Z coverage-options=branch`: `hardware.rs` 98.2% lines / 96.7% branches, `hardware_receipts.rs` 99.0% / 97.2%. `effect_certificate.json` regenerated (only `source_digest`).
- **Hardware claims: review fixes (#20808).** `--check-hw-claims` now verifies the receipts, not only the manifest: new `hardware_receipts` (an independent, strict, bounded receipt parser) reads the listed receipt files, checks their SHA-256 and requires every manifest row to equal its receipt line (symbol, method, domain, kind, cases, certificate, certificate kind, label, cites), in order and exactly once (probes p01, p02, p16, p17). A kind fixes its method and `bmc` holds only for a `bounded(N)` label (p09, p12); a row must list at least the VER18 9.3 assumptions for its kind, method and module (p07, p08); a citing row cites a closed set of its own module and chip (p10, p11); `bounded(0)` and leading zeros are refused (p13). The trust root is `--repo-root` (else the working directory), receipts resolve against the new `--package-dir` mode of the flag, a catalogue, proposal or assumptions directory below the package is refused (`nested`, `nested2`), and the manifest, receipts and trust files must be regular files (no symlink, no special file). API: `check_hw_claims_at(root, package, manifest)`, `read_regular`. Tests: `tests/test_hardware.rs` (24) and the new `tests/test_hardware_files.rs` (20 plus the unix link tests).
- **Hardware claim rows (VER18 8.8, #20808).** New `hardware` module and `--check-hw-claims <manifest>`: reads the `hw-claims-v1` manifest an `ingot4-proofs` emitter writes (one claim row per hardware receipt row: id, symbol, method, domain, rung, cites, assumptions, enumeration or CNF-certificate block), recomputes each row's rung from its own fields with the ladder `tested < bounded(N) < exhaustive < checked` (there is no `proved`: a SAT result checked by our own `drat-check` is `checked`), ranks a citing row with its weakest cited row, and refuses a stated rung or method it does not recompute, the strongest word anywhere in a rung, label, method or kind, a certificate-backed row without `tcb.drat.checker-correct` and `tcb.bitblast.encoding-correct`, an unknown field, a duplicate or unresolved id, and an assumption id outside the signed catalogue and the unsigned proposal. `parse_proposal` reads `code/assumptions/ingot4-ids.proposed.json` (status `assumed` or `floor` only, never an id already signed, `decided_by` must say `PROPOSED`); its ids are reported open and unsigned and cannot be discharged. Nothing existing changes: no report, fixture, catalogue file or pin is touched, and the flag is its own mode (it cannot be combined with `--check`, `--generate` or `--check-lane`). `tests/test_hardware.rs` (21 tests) starts from the real committed manifest and corrupts one thing per test. `effect_certificate.json` regenerated (only `source_digest`).
- **Lane loader toolchain-version controls.** The version-ignored digest and loader tests now mutate `toolchain.version` through the strict JSON value model, derive the replacement from the checked-in value, and assert the actual field changed while other manifest values remain intact. The name-change digest rejection control remains active.
- **Lane-loader toolchain-version fixtures follow the manifest.** The digest and loader tests now read `toolchain.version` from the parsed manifest, mutate only that field, and assert that every unrelated field is preserved. The digest test covers the two observed manifest versions (`3.12.14` and `3.13.18`) plus a third synthetic version, while retaining the toolchain-name sensitivity check.

- **D005a model-lemma report counts.** Serialize `cases`, `discarded`, and `admitted` with exact integer tokens and require each present, nonnegative field to be at most 2^53 when decoding. Model-lemma rows remain diagnostics and do not increase report strength.

- **VER04m E8a D167 zero-argument initializer observations.** The source-derived role reader accepts the exact checked form `M(init()) == true` for a direct zero-argument initializer, pins the example/expression identity, and requires a literal `init_no_argument: true` marker with configuration fields absent. It records attempted/completed/admitted counts independently of the parent verdict; only a passing selected example with `A=C=admitted=1` derives `init: evidenced`. A normal false-model result remains `not-stated`; a panic records one attempt and no usable/admitted completion. The existing one-argument ground-configuration identity remains unchanged. These observations do not attest a compiled setting or a universal configuration claim.

- **VER04m E8b D171a validated host-run snapshot API.** Add an opaque bounded snapshot validator that checks exact Warrant/binding/source/test-manifest bytes against the producer's complete ordered registration plan before exposing points or B1/B2 diagnostics. Raw IDs/kinds/claims/operations must be exact strings; negative-control fault and target fields are checked against source-planned values, and positive rows cannot carry them. Host-only checks reject producer-inconsistent passing closure/init counters while preserving the full loader's historical behavior. The API fingerprint identifies supplied bytes but does not authenticate execution or confer report strength. It retains the full `Evidence::load` and `--check` sidecar gates. Its current package identity profile requires `rust/<package-directory>` with `-` replaced by `_` matching `evidence.bindings`; it does not resolve alternate Cargo aliases.

- **VER04k D005b1 mixed WX-H/WX-G report telemetry.** In the source-derived mixed v1 profile, `Evidence::load` now requires exact per-positive-test operation rosters and typed heap/post/output counters, validates the A/C/R/W/H/B/V/F/U/K/Q/P/X/Y equations, post-row progression, failure notes and opportunities, passing-parent/host-skip rules, and the writer's global failure-entry byte/count caps. `--generate` copies validated telemetry to top-level `operation_observations`; `--check` reconciles exact values against the parsed test manifest. The CLI writer refuses a serialized report above the reader's 16 MiB cap, including repeated or escaped test IDs. Legacy no-feature and single-feature report shapes stay unchanged, and telemetry is not promoted to proof or subject strength. Actual writer round-trip coverage is in the companion Warrant B1 fixtures.

- **VER04m E8a D005b2 by-value role report consumption.** Checked Warrant operations and exact raw `evidence.bindings` bytes now derive the role plan. The reader validates source-ordered positive-test rosters, exact row/init identities, bounded A/C and closure counters, and overlapping B1 values. Reports carry flattened observations, source-derived `closure`/`init` summaries and a three-digest role context only when roles are declared; `--check` rederives all three. These are scoped diagnostic witnesses and do not change strength or claim hidden-state coverage.
  Actual-writer report snapshots cover failed and unevaluable closure cases, an initializer-only profile without B1 observers, and a post-only profile whose unroled operation stays outside the role roster; tests verify snapshot pins and exact equality with checked-in Warrant fixture inputs.
- **VOS-D178 full-report parent consistency.** Reuse the host snapshot validator's E8a parent-verdict predicate in full `Evidence::load` and `verify_evidence`. A role-bearing run accepts only `pass` or `fail` verdicts; a parent marked `pass` is refused when its checked role counters show a violated, unevaluable, unavailable, or short-circuited closure, or an impossible selected-initializer call count. Honest failing diagnostics, unary `A=C=1,D=0` non-witnesses, roleless report shape, and all existing full sidecar gates remain intact. This verifies snapshot consistency only; it does not authenticate execution.
- **VOS-D168 exact JSON integer counts.** Retain numeric tokens when floating-point rounding or overflow would change their integer value, including exponent-cancelled counts whose `f64` view is non-finite. Preserve exact count tokens in both renderers, including lane `cases_by_label` and typed report totals/observation counters; derived property, exhaustive and fuzz totals stop at the exact `2^53` count limit. Typed report fields reject present fractional, underflowed, negative, or oversized counters instead of substituting zero; absent optional legacy counters still default to zero. Ordinary finite floating-point metrics retain their existing behavior. Regenerated the package effect certificate for the current report source.

- **VER-P048 missing cost-bound disposition.** A `407: applicable` profile row is accepted only when the current nonempty Warrant has operations without `steps` bounds. The reporter derives unapproved, evidence-empty CWE-400 and CWE-407 exemptions with typed ids and an exact missing-operation list; partial bounds cannot discharge CWE-400, and existing CWE-407 exclusions with gaps remain invalid. The verifier now compares every computed exemption field, not just its rationale.

- **VER-P047 refusal-only source-equivalence fallback.** Packages with fully public operations and no declared step-cost obligation can anchor each report claim with an exact `source-equivalence` entry only when the Rust-subset/WIR frontend actually refuses that bound public export. Producer and checker share a bounded in-memory source-frame probe; Cargo target selection uses the `toml` crate on capped manifest bytes and supports only the default `src/lib.rs` target. Symlinked source trees, custom targets, cfg/unknown attributes, root macros, ambiguous exports and unsupported manifests fail closed. The checker enforces the canonical id, symbol, pins, reviewed `proofs_not_live` opt-in, empty certificate list and zero bound; accepted exports or altered statuses fail closed. These rows stay `not-live`, never discharge CWE rows, and leave E5 nonpassing. Existing constant-time/steps proof handling and CWE calculations are unchanged.

- **Runner package scanned for stray bytecode** (WD-004b3).  For the Python lane the loader now also runs the sourceless-bytecode scan over the runner's package, `code/packages/python/warrant-corpus` (whole, `tests/` included, which the digested runner root `src/coding_adventures_warrant_corpus` never reads): a `*.pyc` or `*.pyo` outside `__pycache__` (case-insensitive) is `uncovered-source`, links are refused, only the package-root `.venv` is skipped; a missing runner package fails closed.  The test repo copies that package; new test `the_runner_package_is_scanned_for_stray_bytecode_too`.  `effect_certificate.json` regenerated (only `source_digest`).
- **Windows root containment** (WD-004b2).  `Evidence::load` reaches the repository root through `Path::canonicalize`, which on Windows is an extended-length `\\?\D:\a\coding-adventures\coding-adventures` path; the shared containment rule refuses every `\\?\` path as a device path, so every real-evidence load failed with "resolves outside the repository root" on Windows only.  New `lane_loader::plain_root_text` rewrites the exact `\\?\X:\...` and `\\?\UNC\server\share\...` forms of the OS-produced root to their plain spelling before the containment question (the caller's `rel` is never changed, and a verbatim text containing `.`, `..` or `/`, a `Volume{}` or a `\\.\` path is left alone and refused).  `lexical_containment` and the conformance kit are unchanged, so device names and `..` are still refused.  Linux tests drive `PathFlavor::Win32` with the CI strings.  `effect_certificate.json` regenerated (only `source_digest`).
- **Review round 5** (WD-004b2).  Go: a `go.work` or `go.work.sum` (file, directory or link) in the package root, the runner root or any directory above either, up to and including the repository root, is refused (`go-mod`), because a workspace `replace` overrides the pinned `go.mod` files and could point the runner module at another directory (checked before the digests; reached through the loader's contained, link-refusing path helper).  The Go lane BUILD and BUILD_windows files (`ct-compare`, `warrant-corpus`) now run every `go` with `GOWORK=off` (`set GOWORK=off&& ...` on Windows, the existing convention there).  Python: any `*.pyc` or `*.pyo` under the package root that is not inside a `__pycache__` directory is refused (`uncovered-source`, as is a stray compiled file in the source root); this closes a sourceless `tests/shutil.pyc`, which the digest walk never examined.  Links are refused during that scan, and the package-root `.venv` (recreated by `uv venv --clear`) is not scanned.  `effect_certificate.json` regenerated (only `source_digest`).
- **Review round 2** (WD-004b2).  `vendor`, `node_modules` and `dist` are refused instead of skipped, `go.sum` is no longer ignored, and both Go `go.mod` files are pinned exactly (`go-mod`: module path, `go` line, one `require` and one `replace` of the runner to `../warrant-corpus`).  The Python lane records `pycache_isolated: true` in its manifest (the runner runs under a private `sys.pycache_prefix`, so a forged `__pycache__/*.pyc` is never executed whatever ran before): `parse_lane_manifest` requires it (true) for the Python lane and refuses it elsewhere, and only then does the loader ignore `__pycache__` (`source_tree_digest` takes a `pycache_isolated` argument).  The unclaimed list is five (adds `go.mod go directive version` and `contents of directories the Go tool ignores`); `rust/ct-compare`'s report regenerated (only the three lanes' `unclaimed`).  `effect_certificate.json` regenerated (only `source_digest`).
- **Security-review follow-up** (WD-004b2).  `source-fresh` now fails closed: a regular file in the source root (or runner root) that no digest rule selects and that is not in the spec-listed ignore set is `uncovered-source` (`.so`, `.node`, `.s`, `.syso`, `.c`, `.json`, wrong-case `EVIL.PY`, a nested `go.mod`, an orphan `__pycache__/*.pyc`); root `go.mod` and `go.sum` stay a listed residual (the Go runner does not digest them).  `--check-lane` prints the absolute `repo root:` it checked.  `effect_certificate.json` regenerated (only `source_digest`).
- **Lane rungs in the package report, `--check-lane`, `--require-active`** (WD-004b2, VER04i 8.3).  New
  `lane_report` module and a required `lanes` array in `assurance_report.json`: one rung per registry lane, `live`
  only when `load_lane` passes every named readiness check, `planned`, or `absent`; `release_ready` is always `false`
  and `sandbox` always `absent` (no lane arms a jail yet, CAP-RT-1xx).  Derived from the consumer registry and the
  loader only; the Rust proof, effect and weakness evidence, the rungs E0 to E5 and the verdict are not read or
  changed.  `--check` re-derives the lanes (`LaneMismatch`, `LabelOverclaim`, `StaleEvidence`) and the offline checker
  refuses a malformed array (`InvalidLaneRung`).  An `active` row that fails to load fails `Evidence::load`; no registry
  file is an empty lane list; a broken or linked registry is an error.  New CLI: `--check-lane <lane>/<name>
  [--repo-root D] [--require-active]` (absent and planned exit 0 and are printed as ABSENT or PLANNED unless
  `--require-active`; an active lane that fails to load exits 1).  `Evidence` gains `lanes`, `AssuranceReport` gains
  `lanes`, `CheckError` gains `InvalidLaneRung`, `EvidenceCheckError` gains `LaneMismatch` and `LabelOverclaim`.
  Regenerated with `--generate` (keeping each `--commit`): the six adopters that use this tool (arithmetic,
  ct-compare, gf256, logic-gates, lzw, wasm-leb128); the only field that changed in each is `lanes` (ct-compare: go,
  python and typescript live; the others: three absent rungs).  `effect_certificate.json` regenerated (only
  `source_digest` moved; declared effects and capabilities unchanged).
- **`source_sha256` and `runner.src_sha256` are recomputed** (WD-004b2).  `lane_loader::source_tree_digest`,
  `runner_root`, `binding_source`, `SourceKind`.  Per-lane rules (python `*.py`, `*.pyi`, `py.typed`; typescript `*.ts`
  except `*.test.ts`; go `*.go` except `*_test.go`), the walk reaches its root under the loader's path rules and
  examines every entry with `symlink_metadata` before its name (links are refused even under a skipped name), skips
  non-regular files unopened, refuses non-UTF-8 names, and is bounded (depth 32, 8 MiB a file, 4096 files, 64 MiB in
  total).  The checked-in digests written by the Python, TypeScript and Go runners are reproduced exactly.  Readiness
  is ten checks (`source-fresh`, `runner-source-fresh` added); the unclaimed list is three.  New load codes
  `source-tree`, `stale-source`, `stale-runner`; the loader's sandbox word is now `absent`.  Still open: the
  check-to-open window (documented), junction and reparse-point tests on a Windows runner, the sandbox.

- **WD-100b security-review follow-up.**  `refused_component` also refuses any win32 child component with a `:`
  (alternate data streams and device suffixes), takes the reserved stem before the first `.` with trailing spaces
  trimmed (`CON .txt`), and adds `CONIN$`, `CONOUT$` and `COM`/`LPT` with a superscript 1, 2 or 3.  `CLOCK$` and
  fullwidth `CON` stay ordinary.  Fixture test now 141 cases.  `effect_certificate.json` regenerated again (only
  `source_digest`; capabilities unchanged).
- **WD-100b: ASCII-only win32 folding and reserved names in `lexical_containment`.**  The win32 flavour folded
  names (and the UNC server and share) with `str::to_lowercase`, which is full Unicode (the Kelvin sign equalled
  `k`); it now uses `to_ascii_lowercase`, so every non-ASCII code point is compared exactly and a non-ASCII case
  variant is "not inside" (fails closed).  A win32 child with a reserved device name (`CON`, `PRN`, `AUX`, `NUL`,
  `COM1`..`COM9`, `LPT1`..`LPT9`, with or without an extension) or a component ending in a dot or space is never
  inside (`refused_component`).  The shared-fixture test now runs 120 cases (43 new) and a new test pins the names,
  look-alikes and the non-ASCII pairs.  `effect_certificate.json` regenerated (only `source_digest` moved; declared
  effects and capabilities unchanged).  `validate_repo_path` (registry paths) already refused these names and is
  unchanged.

- **Safe lane artifact loader** (WD-004b1, VER04i 8.2).  New `lane_loader` module (library only; no CLI or
  report change, those are WD-004b2): `read_repo_file` (bounded, lexically contained in the host path flavour,
  every symbolic link refused, regular files only), `lexical_containment` (the lane runners' shared rule, both
  flavours), `canonical_json` and `labels_manifest_digest` (`toolchain.version` blanked, name kept; reproduces the
  Python, TypeScript and Go runners' `manifest_sha256`), `parse_domain_labels` (closed schema, labels re-derived from
  domain descriptors), `load_lane` and `load_active_lanes` (registry join, raw digests of spec, corpus, TFV and binding,
  the WD-004a join, eight named static readiness checks).  `LoadedLane::render_readiness` ends with the unclaimed list
  (source freshness, runner source digest, toolchain authenticity, build execution, sandbox) and `release_ready: false`.
  `runner.src_sha256` and `source_sha256` are format-checked only.  `lane_evidence` only widened `CORPUS_DIR`,
  `CORPUS_FILE`, `SPEC_FILE` to `pub` and `validate_repo_path` to `pub(crate)`.  The legacy Rust loader and every Rust
  adopter's `assurance_report.json` are unchanged.
- **Registry flip.**  `consumers.json` lists `go/ct-compare`, `python/ct-compare` and `typescript/ct-compare`, all
  `active`; `test_lane_evidence.rs` no longer pins the Python row to `planned` and builds its planned case from the
  checked-in registry.

- **Multi-language `LanguageSafetyProfile` and fail-closed non-crypto CWE-208 exclusion** (VER-W0-A; closes blockers for Music and DSP packages):
  - **CWE-208 (`Observable Timing Discrepancy`)**: When `ctx.constant_time_claims.is_empty()`, `ctx.evidence.ct_proof_ids.is_empty()`, `!ctx.has_secret_ops`, and `!ctx.evidence.no_secret_operand_ids.is_empty()`, mark CWE-208 as `Excluded` under the `no_secret_inputs` safe subset citing both `"capability-audit::no-secret-inputs"` and `"warrant-spec::all-operands-public"`. Any missing attestation, unproven constant-time obligation, or secret operation strictly fails closed (`MatrixError::OpenRow`). `verify_evidence` and `checker.rs` cross-check both attestations and verify zero secret ops or constant-time claims/proofs exist.
  - **Multi-language `LanguageSafetyProfile`**: Introduced `LanguageSafetyProfile` enum (`SafeRust`, `GcManaged { language: String }`, `ManualMemoryChecked { language: String }`) to model language memory safety invariants for Family 1 (CWE-416, 787, 125, 415, 476, 190).
    - `PackageAuditContext::default()` is strictly fail-closed (`is_safe_rust: false`, `ManualMemoryChecked("unknown")`).
    - `GcManaged` qualifies GC runtimes as FFI-free and `unsafe`-free; any presence of `unsafe_exceptions` fails closed into `ManualMemoryChecked` discharge/exemption.
    - `GcManaged` prevents blind exclusion of CWE-94 (Code Injection) and CWE-1321 (Prototype Pollution): TypeScript/JavaScript require static analyzer evidence (`has_eval_analyzer_evidence`, `has_prototype_analyzer_evidence`) or fail to unapproved exemptions; Python requires analyzer evidence for CWE-94 while CWE-1321 is excluded (no JS prototype chain).
    - `ManualMemoryChecked` (C, C++, FFI, unsafe Rust): Family 1 cannot be excluded and must be `Discharged` via evidence/proofs or recorded as an unapproved exemption; only cites `"effect-certificate::unsafe-exception"` when exceptions actually exist.
  - **Registry synchronization**: Updated `weakness-registry-v1.json`, `VER15-weakness-registry.md`, and `VER01-assurance-report.md` to define the `no_secret_inputs` safe subset for CWE-208 and qualify `gc_runtimes` for Family 1 as FFI-free and unsafe-free with checked/bounded arithmetic.
  - **Adopter reports**: Regenerated `assurance_report.json` for non-crypto adopters (`wasm-leb128`, `logic-gates`, `arithmetic`, `lzw`) reflecting the clean `Excluded` status under `no_secret_inputs`.
  - **Tests**: Added comprehensive literate unit tests in `tests/test_language_safety_and_cwe208.rs` covering all fail-closed security review conditions, and updated existing integration test assertions.

- **`--profile-kind` pins the profile kind** (security review finding).  `--check` and `--generate` accept
  `--profile-kind transform|decompressor` and refuse a profile file with another kind
  (`AuditProfile::verify_pin`); lzw's BUILD lines pin `decompressor`, arithmetic's `transform`.
  Spec notes that profile files are read through symlinks, bound by `profile_sha256`.
- **Audit profiles are data, not code** (VER04h section 9 item 22; closes backlog AR-001,
  narrows LP-010b).  The `AuditProfile` enum, its `FromStr` and the per-variant wording
  `match` arms are gone; `AuditProfile` is now a struct loaded by the new `profile` module
  from `<package>/assurance-profile.json` (`warrant-assurance-profile-v1`: `name`, `kind`
  `transform|decompressor`, `rows` 326/327/407 and optionally 409 for a transform; exact
  keys, unknown keys refused, `excluded` the only applicability).  `Evidence::load` reads it
  (no file, no report; there is no default profile) and `generate_package_report` lost its
  `profile` argument.  `AssuranceReport.profile` is the name and the new
  `profile_sha256` binds the file's exact bytes: `verify_evidence` refuses an edited profile
  (`StaleEvidence`) and a name mismatch.  The security semantics stay in code: CWE-326/327
  exclusions are refused beside a `rand:` capability, CWE-407 beside an operation with no
  `steps` bound, CWE-409 for a `decompressor` (rejected at load) or beside an `output` row.
  New `verify_rederivation` (run by `--check`, closes AR-001) rebuilds the matrix from the
  evidence and the profile and compares every row and exemption rationale.  `verify_profile`
  now takes `Option<&str>`; `--profile NAME` is an optional pin.  The six adopters'
  `assurance-profile.json` carry the previous wording verbatim and their
  `assurance_report.json` files differ by one added `profile_sha256` line.  Tests:
  `tests/test_assurance_profile.rs`.  Effect certificate re-emitted.
- **The audit profile is recorded in the report and checked** (CWE-409 security review,
  finding 1, low).  `AssuranceReport` gains `profile` (`AuditProfile::as_str` / `Display`,
  emitted as one `"profile"` string, so the JSON stays deterministic and byte-stable;
  required on parse, so a pre-profile report is refused).  `verify_evidence` step 6c rejects
  an `excluded` CWE-409 row when the recorded profile decompresses
  (`lossless-compression`), which closes the hole where a decompressor whose Warrant
  document had no `output` row, generated under the default `comparison` profile, produced
  and verified an excluded row.  New `verify_profile(report, expected)` and `--check
  ... --profile P` reject a report recorded under a different profile; `rust/lzw`'s BUILD
  lines pass `--profile lossless-compression`, so the build, not the report, decides what
  the package is (`rust/arithmetic`'s BUILD lines likewise pass `--profile bit-arithmetic`).
  The ct-compare, gf256, wasm-leb128, logic-gates, lzw and arithmetic
  `assurance_report.json` files were regenerated (`--generate --commit <unchanged>
  --profile <its profile>`): each differs by exactly the one new `"profile"` line.
- **`decompression_bounds` no longer skips thin evidence** (finding 2, low).  Every
  `output-bound` suite must have run at least one case (`cases + iterations >= 1`) and every
  `output-bound` entry must carry both `max_observed_heap` and `bound_at_max`; a missing
  field is refused by name instead of the entry being skipped.  Checking that the document's
  `output` magnitude matches the cited bound needs the manifest to record the evaluated
  `output` bound, so it is backlog row LP-010a.  Tests: `tests/test_lzw_report.rs`.
- Add a separate strict parser for `warrant-lane-evidence-v1` manifests and
  the per-corpus consumer registry. This structural API does not run bindings,
  attest source/build/toolchain freshness, or change the Rust-only legacy loader.
- **CWE-409 (decompression bomb) is derived, never excluded, for a decompressor**
  (first adopter `rust/lzw`; VER04h section 9, VER04j section 6, VER15 `bounded(k)`).
  The matrix used to print the same row for every package: *excluded*, "package
  implements no decompression or archive decoding routines". True for a LEB128 codec
  or a gate library, false for `lzw`, whose `decompress` turned a 15 KB stream into
  40 MB (SEC-002). The row is now `cwe_409` in `matrix.rs`:
  excluded only when the profile does not decompress AND the Warrant document declares
  no `output` bound row (so neither a wrong `--profile` nor an absent flag can hide an
  amplifier); otherwise it is derived from the document and the test manifest
  (`Evidence::decompression_bounds`): every operation with an `output` row must also
  have a `heap` row, passing exhaustive + property + fuzz `<op>/output-bound` suites,
  and no observed entry whose `max_observed_heap` exceeds its `bound_at_max`
  (`TestEntry` gains both as optional fields). Complete evidence gives a *bounded*
  discharge that cites the suites and says "not proved for every input"; anything
  missing, failing or over its bound is an open row, so no report is generated (the
  same fail-closed outcome as the other rows). New profile `AuditProfile::LosslessCompression`
  (`--profile lossless-compression`): true CWE-400/326/327/407 sentences for a
  compressor, and CWE-409 is applicable under it even for a document with no `output`
  row. `verify_evidence` step 6c re-derives the facts in both directions: a report that
  excludes CWE-409 for a document with an `output` row, discharges it on evidence the
  manifest does not support, cites a different id set than the passing suites, or
  records an exemption, is `EvidenceMismatch`. The ct-compare, gf256, wasm-leb128 and
  logic-gates reports regenerate byte-identically (their documents have no `output`
  row). Tests: `tests/test_decompression_bomb.rs` (matrix pass cases, one fail-closed case
  per missing fact, the profile, the earlier adopters keep their exclusion) and
  `tests/test_lzw_report.rs` (the real `lzw` manifests: discharge, byte-for-byte
  regeneration, generation refused on a mutated manifest, `--check` refusals at
  both the assumption rules and step 6c). `effect_certificate.json` re-emitted
  for the new source digest.
- **`AuditProfile::BooleanLogic` (`--profile boolean-logic`)**: true CWE-400/326/327/407
  sentences for pure Boolean logic (first adopter `rust/logic-gates`: gates and
  combinational blocks over single bits). The `varint-codec` sentences name LEB128, so
  using that profile for a gate library would have put a false sentence in a report.
  CWE-400 states the real bound (fixed CMOS evaluations per gate, linear n-input
  gates and multiplexers, 2^n lines for at most 16 decoder inputs). Parsed by
  `--profile`, listed in the unknown-profile error. Tests: `tests/test_no_secret_operands.rs`
  (`the_boolean_logic_profile_...`). The ct-compare, gf256 and wasm-leb128 reports
  regenerate byte-identically. `effect_certificate.json` regenerated for the new
  source digest.
- **`AuditProfile::BitArithmetic` (`--profile bit-arithmetic`)**: true CWE-400/326/327/407
  sentences for adders and an ALU over bit vectors (first adopter `rust/arithmetic`).
  A new profile is genuinely needed: the `boolean-logic` sentences say "logic gates and
  combinational blocks over single-bit values only" and bound a 2^n decoder, both false
  for a 16-bit adder, and the `varint-codec` ones name LEB128. CWE-400 states the real
  bound (a fixed number of gate evaluations per adder stage, a constant number of
  passes linear in the operand length, a result exactly as long as the operands, no
  width-driven allocation). The profile changes wording only, never the verdict logic.
  Parsed by `--profile`, listed in the unknown-profile error. Tests:
  `tests/test_no_secret_operands.rs` (`the_bit_arithmetic_profile_...`,
  `the_arithmetic_report_...`). The ct-compare, gf256, wasm-leb128 and logic-gates
  reports regenerate byte-identically. `effect_certificate.json` regenerated for the
  new source digest.
- **`verify_evidence` step 6b closes the converse forgery**: a CWE-208 row that cites
  the attestation `warrant-spec::all-operands-public` is now rejected
  (`EvidenceMismatch`) unless the report also carries the not-applicable exemption
  `EXEMPT-CWE-208-NO-SECRET-OPERANDS`. Before, the facts were re-derived only when
  that exemption id was present, so the attestation could be cited under another
  exemption id (e.g. `EXEMPT-CWE-208-GATE-LEVEL`) and pass. Test:
  `the_attestation_cannot_be_cited_under_a_different_exemption_id` (written first,
  failed before the fix). Security-review finding, low severity. `effect_certificate.json`
  re-emitted for the new source digest (no other change).
- **CWE-208 "not applicable" for a document with no secret operand** (first adopter
  `rust/wasm-leb128`; VER04h section 9 item 20). The matrix knew a live constant-time
  proof (gate-level exemption) and a `not-live` one ("applicable and unaddressed");
  a document labelling every operand `public` has neither and got an open row. New
  derived attestation `warrant-spec::all-operands-public` (`Evidence::attestation_ids`,
  reserved in `ATTESTATION_IDS`), present only while the spec on disk declares an
  operation and every parameter of every operation has a `labels` row and none is
  `secret` (`OpFacts::labelled_public`; an unlabelled parameter does not count as
  public). With it and no constant-time entry at all, CWE-208 is the unapproved
  exemption `EXEMPT-CWE-208-NO-SECRET-OPERANDS` (kind `not-applicable`, empty derived
  assumption list). An exemption, not an exclusion: the registry has no safe subset
  for CWE-208. It is a separate branch keyed on a new `AuditEvidence::
  no_secret_operand_ids` field whose default (empty) keeps the row open, so nothing
  that was fail-closed became permissive. `verify_evidence` refuses the exemption
  id unless both facts hold (`EvidenceMismatch`), and citing the attestation where
  it does not hold is `UnknownEvidence`. Tests: `tests/test_no_secret_operands.rs`
  (matrix branches, default fail-closed, forged gf256 reports).
- **`AuditProfile::VarintCodec` (`--profile varint-codec`)**: true CWE-326/327/407
  sentences for a LEB128 codec instead of the GF(2^8) or comparison ones.
- The ct-compare and gf256 reports regenerate byte-identically (`--generate` with
  their recorded `--commit` and profile, then `git diff`: no change).
- `effect_certificate.json` regenerated for the new source digest.

- Regenerate `effect_certificate.json` with the hardened analyzer 0.3.0: both entry points (`generate_ct_compare_report`, `generate_package_report`) now carry the declared effect set (the analyzer requires entry-point effects to equal `declared_effects`).

## 0.2.0 (2026-11-10)

VER13 AS-001a part 2: reports cite the assumption catalogue, pin it, and
`--check` enforces the report-side assumption rules. The report format changes
(breaking), hence the minor version bump.

- New module `catalogue`: loads `code/assumptions/catalogue-v1.json`,
  `evidence-kinds.json` and `non-claims.json`, found by walking up from the package
  directory. Fails closed on a missing, oversized (1 MiB / 256 KiB / 64 KiB, checked
  while reading), non-UTF-8 or malformed file: unknown or missing fields, duplicate
  keys, out-of-vocabulary values, dangling or cyclic `depends_on`/`refines`,
  inconsistent `refines`/`refined_by`, the catalogue-side AC-3/AC-8/AC-11/AC-15
  shape rules, evidence kinds named but not defined (or defined but unused), and
  evidence-id patterns that overlap or leave their manifest's namespace.
- New module `assumptions`: derives each claim's assumption list (every entry whose
  `applies_to` matches the label, claim kinds and package, closed over
  `depends_on`/`refines`/`refined_by`), the new report-level `assumptions` list, and
  each exemption's list (VER13 section 3.9); and checks AC-1..AC-14 with the spec's
  diagnostic names (`UnknownAssumption`, `EmptyAssumptions`, `UnevidencedDischarge`,
  `SilentlyDroppedAssumption`, `LabelOutranksAssumptions`, `PartialUmbrella`,
  `StackMismatch`, `FloorDischarged`, `PinMismatch`, `UnusedAssumption`,
  `StaleAttestation`, `NonClaimReported`, `ExemptionAssumptionMismatch`,
  `CatalogueDrift`). `verify_evidence` runs them before the field comparison
  (`EvidenceCheckError::Assumption`).
- Report format: new `catalogue` pin object and top-level `assumptions`; each proof
  gains `stack` (`host-rustc`), `rung` (`R0`), `discharged` and `remaining_by_layer`;
  each exemption gains `assumptions`. All are parsed strictly (absent or mistyped is
  an error, not a default). The legacy strings `compiler.preserves_timing`,
  `memory.unaliased`, `heap-bound:unchecked`, `depth-bound:unchecked` are now seeds
  resolved through the catalogue (`wir.bound.*-unchecked`).
- `Evidence` gains `package_id`, `catalogue`, `manifest_sha256` and `pinned` (an
  optional per-entry build tuple, rule AC-9). `verify_evidence` checks that the
  report is for the evidence's package; `generate_package_report` refuses a mismatch.
- The `pass`-verdict rule against unchecked rows also matches `*-unchecked` ids.
- CLI: `--strict` turns the AC-10 unused-assumption warning into a failure; unused
  entries are printed as `warning: AC-10 UnusedAssumption: <id>`.
- Tests: `tests/test_assumptions.rs` (a falsification test per rule, positive
  controls for a backed discharge and a pinned per-run discharge, loader negatives,
  strict report parsing, the CLI `--strict` path). Test sandboxes copy
  `code/assumptions/`.
- `effect_certificate.json` regenerated.
- Security review (LOW findings): the catalogue is loaded from the repository root at
  which the package's Warrant document was found, which must be a strict ancestor of
  the package directory (`CatalogueSet::load_for_package`); `CatalogueSet::locate`
  refuses a catalogue at or inside the package. Evidence-kind patterns are capped at
  4096 in total and the overlap check compares only within (length, namespace)
  buckets. Tests: `ac14_a_package_cannot_shadow_the_repository_catalogue`,
  `ac14_the_evidence_kind_pattern_count_is_capped`.

## Unreleased (before 0.2.0)

- Security fixes (review of the gf256 / package-agnostic branch):
  - M1: the CWE-400 and CWE-208 rows are derived from *every* steps-bound / constant-time obligation, not only the live ones. A manifest in which some operations pass and others are `not-live` or `unchecked` can no longer discharge CWE-400 or cite WIR proofs for CWE-208 on the strength of the passing operations (`AuditEvidence::{step,ct}_unproven`; `weakest()` and the CWE-125/787 bounds row consider every obligation; `unchecked` blocks as it did before the generalisation). `--check` re-derives the same rule (`verify_evidence` step 6): a report whose CWE-400 row is `discharged`, or whose CWE-400 / CWE-208 row cites a proof id of that kind, while any obligation of the kind is not a ranked pass, is an `EvidenceMismatch`.
  - L1: a `not-live` proof entry is an opt-in. It must carry no certificates, the label `not-live` and a non-empty `note`, and its operation must be declared `proofs_not_live=<reason>` in the package's `evidence.bindings`; `Evidence::load` (hence `--check` and `--generate`) rejects it otherwise.
  - L5: `--generate` reads `Cargo.toml` through `read_capped` and takes the version from the `[package]` table only (`evidence::package_version`); a `version` in `[dependencies.*]` or `[workspace.package]` is no longer picked up.
  - `effect_certificate.json` regenerated. Tests: `tests/test_mixed_proofs.rs`.
- Integration of package-agnostic generation with the hardened checker: E5 is `pass` only when every operation has a ranked-label pass (the hardened per-operation rule), `not-live` only when the remaining obligations are recorded `not-live`, and `fail` otherwise; an absent optional bench manifest has no source binding to go stale while a present one is still checked; `effect_certificate.json` regenerated for the new `generate_package_report` entry point.
- Round-2 security fixes:
  - N1: `has_unsafe_token` is a stricter lexer (char/byte literals are exactly `'` + escape-or-char + `'`, lifetimes/labels distinguished, `b""`/`c""`/raw strings with any `#` count, nested comments) and fails closed: an untokenisable file counts as containing `unsafe`.
  - N2: `source_sha256` binds every `src/**/*.rs` (shared `test_bootstrap::manifest` framing); editing any source file makes `--check` fail as stale.
  - N3: manifest counts must be integers in `0..=2^53` (no clamping) and per-operation totals use checked addition.
  - `--allow-unverified` prints each accepted id and states the flag is temporary (WD-008).
- Security review fixes (VER04h section 9, checks 8-16):
  - B1: duplicate claim ids are rejected, the claim count must equal the derived count, and every claim is compared by exact id.
  - B2: `--check` validates `exhaustive.status`, requires a ranked `proof.label`, and rejects unchecked assumptions under a `pass` verdict; rungs E3/E4 are judged per operation and E5 requires ranked labels.
  - B3: the effect certificate is parsed strictly; constructs naming `unsafe`/`ffi` (any case) are unsafe-bearing; `src/**/*.rs` is scanned for `unsafe` and a certificate without a matching exception fails.
  - B4 (partial): passing obligations must cite a certificate and carry `obligation_sha256`; claims carry `proof.certificate_kind` (`trivial-miter` / `miter`) and `--check` requires the mark. Recomputing the digest from source is WD-009.
  - B5: test and bench manifests carry and are checked against `source_sha256`.
  - B6: the spec path must be `code/specs/<package>.warrant` (relative, no `..`), identical in both manifests, and every manifest must name the spec's module.
  - B7: duplicate ids (within or across manifests), ids colliding with attestation ids or `unverified::`, and duplicate JSON keys are rejected.
  - B8: the no-unsafe contradiction check uses structured fields instead of the `reason` text.
  - B8: `--check` fails on `unverified::` ids unless `--allow-unverified` is given.
  - B9: manifests, sources and reports are capped at 16 MiB, certificate files at 64 MiB.
  - New error variants `EvidenceCheckError::{DuplicateId, TrivialCertificateUnmarked}`; `ProofEvidence` gains `certificate_kind`.
- Package-agnostic generation (second package: `rust/gf256`). New
  `generate_package_report(package, version, commit, registry, evidence,
  profile)`; `generate_ct_compare_report` is now a thin wrapper and ct-compare's
  checked-in report is unchanged. `--generate` takes the package id and version
  from the package directory (`rust/<dir>`, `Cargo.toml`) and a `--profile
  comparison|field-arithmetic` that selects which true sentence the three static
  attestation rows (CWE-326/327/407) carry.
- Proof obligations may be recorded `not-live` (attempted, refused by the
  tooling, with the blocker in `note`): such a claim has no proof block and cites
  no proof id, rung E5 is `not-live` rather than `fail`, and CWE-208 / CWE-400
  become *unapproved exemptions that quote the recorded blocker* instead of an
  open row. Erasing the entries is not an acknowledgement: a spec that declares
  `secret` labels or `steps` bounds without an entry still fails closed
  (`UncoveredClaim`), and a missing proof manifest still fails to load. The bench
  manifest is optional (no manifest, no benchmark evidence to cite).
- Tests: `tests/test_package_report.rs` (gf256 report derives, verifies and
  matches the checked-in file; not-live handling; stale source, count drift and
  forged-promotion falsification; ct-compare reproduced exactly).

- VER04h / VER-P030: the report is derived from evidence manifests, never written by hand.
  - `generate_ct_compare_report` now takes an `Evidence` (loaded from `evidence/{test,proof,bench}-manifest.json`, the effect certificate and the Warrant document) and contains no evidence literal: case counts, fuzz iterations, proof labels, certificate digests, rungs and every `PackageAuditContext` flag are computed.
  - New `evidence` module with `Evidence::load`, `derive_claims` and `verify_evidence`; `--check` now also cross-checks the report against the manifests and fails closed on unknown evidence ids, failing cited evidence, count/label/digest drift, certificate files that are missing, mis-hashed or rejected by the DRAT checker, Warrant claims/examples/obligations with no evidence, stale manifests (spec or source hash), and a no-unsafe claim next to a declared `unsafe_code` exception.
  - Report claims gain `evidence` (manifest ids) and `exhaustive` fields.
  - AF-22: memory-safety CWE rows are no longer `excluded` on a false "no unsafe" basis when the certificate declares an unsafe exception: CWE-125/787 are discharged from bounds-checked proofs (bounded), CWE-416/415/476/190 become unapproved exemptions.
  - CWE-400 and CWE-208 rows cite real manifest ids; rows resting on static claims no tool checks carry `unverified::` ids and a reason suffix.
  - Falsification tests for every failure mode (`tests/test_evidence.rs`).

## 0.1.0 (2026-11-08)
- Initial release of `coding_adventures_ca_assurance_report` (VER15 / VER01 / VER-P028).
- Implementation of weakness registry parsing (`weakness-registry-v1.json`).
- Per-package weakness matrix construction and deterministic closure validation.
- Evaluation of publication rungs (E0-E5) with non-live rung isolation.
- Mechanical computation of unapproved exemptions (CWE-208 gate-level floor).
- Machine-readable assurance report generation and standalone verification (`--check`).
- Zero third-party dependencies (`#![deny(unsafe_code)]`).
