# SAFEX12 — Source-linked receipts for bounded SafeX conformance runs

**Status:** Normative contract for the bounded local receipt writer, runner, and verifier. It introduces no public regex API, assurance row, or release-tier change.

**Parent:** #21188, under #21155 and language gate #21152. This slice consumes the Rust-only source grammar work in [SAFEX10](SAFEX10-independent-source-language-oracle.md) and bounded semantic/API work in [SAFEX05](SAFEX05-rust-language-evidence.md). It does not replace either oracle or expand the SafeX profile in [SAFEX00](SAFEX00-checked-pattern-language.md). Warrant v0/v1 and VER04h/VER04i are referenced only where their existing manifest and evidence conventions are reused.

**Implementation baseline:** Reconstructed as a parent-relative change on public main. Each receipt pins its caller-selected commit; older validation observations remain historical evidence. The complete source and API targets each contain 13 tests. Both include strict receipt-fragment checks; the API target also includes the required public-API mutation control. These finite results do not establish all-source or all-input correctness.

The local runner example has ten unit tests, including focused checks that
temporary directories are owner-only on Unix and that restoration and
non-forcing worktree cleanup errors are both reported. This is a separate
runner suite and does not change the SAFEX16 source/API counts.

## 0. Purpose and boundary

SAFEX05 and SAFEX10 define useful finite checks. A green test process alone does not identify which source tree, grammar/profile, model, fixture, compiler, test executable, command, or run produced that result. SAFEX12 defines the smallest receipt chain that makes those bounded executions reviewable and rejects stale, partial, substituted, or self-asserted results.

The chain has three distinct parts:

1. **Harness report:** emitted by the source-oracle and semantic-miter loops from counts and outcomes actually observed while running. It states exactly which finite rows were attempted, passed, refused, or errored.
2. **Run receipt:** emitted by a narrow, fixed runner that builds and executes only the designated SafeX targets, captures the actual binary, argv, exit status, and fresh harness report, and binds them to reviewed source/build inputs.
3. **Bounded verifier:** recomputes expected input identities from the caller-selected committed source/claim inputs and checks the run receipt and harness report. It never chooses or runs a command from receipt content.

A receipt is identity and execution linkage. It is not a signature, authority grant, proof of Rust semantics, proof of complete grammar support, or a release tier. Local unsigned provenance remains a stated assumption. The local runner cannot make a red or unresolved source-conformance check green.

## 1. Claims this receipt may support

A verified receipt may state only:

- the exact independent source-oracle fixture and profile were executed for their declared bounded source domain, with actual outcome counts;
- the exact independent reference-model and input domain were executed against the public checked compile/match API for their declared bounded semantic domain, with actual compile attempts, comparisons and outcomes;
- the named, reviewed mutation controls were run and detected, with their actual results; and
- the test binary, subject source tree, support code, fixtures, profile/model definitions, dependency lock, build configuration, toolchain, invocation and output all match the caller's expected inputs for one named committed tree.

Use the phrase **bounded exhaustive over the named domain** only where every generated row in the finite domain ran and passed. Keep sampled, example-only, resource-refused, failed, and not-run results distinct. Resource refusal is never silently treated as grammar rejection or a skipped passing row.

## 2. Explicit non-claims

No receipt from this slice establishes:

- all SafeX source strings, all regular expressions, all Unicode scalar values, arbitrary input length, or arbitrary user patterns;
- correctness outside SAFEX05's finite AST/input model and SAFEX10's fixed source-token fixture;
- behavior of constructs excluded from the checked profile or constructs not named in the reports;
- capture values, offsets, iteration, replacement, match-priority details not covered by the boolean model, or consumers outside the checked public API;
- soundness of the engine's resource accounting, constant-time behavior, heap/step bounds, memory safety, source-to-WIR fidelity, or any unbounded proof;
- non-Rust language support, Warrant Text-v2, public publishing, or a higher VER31 assurance tier; or
- protection against an attacker who can replace the trusted source tree, runner, expected claim files, build host, toolchain, output, or verifier. A local hash chain is not authorization or a digital attestation.

Every harness report carries an explicit omissions list; the verifier requires the expected omissions for this profile and refuses an omission field that is absent, edited, or made more favorable.

## 3. Trusted inputs and measured identities

The verifier derives expected identities from caller-selected trusted repository inputs, not from hashes or expected values supplied only by a receipt. The caller selects a full Git commit object ID and a closed profile ID. Receipt fields never select a Git revision, test target, compiler command, executable path, feature set, or shell fragment.

The identity set is a **measured input inventory**, not a claim that every input a compiler or build script could observe has been enumerated:

| Identity | Required material and rule |
|---|---|
| Repository tree | Full commit object ID and identities for the selected committed paths. The runner refuses changes to selected tracked/untracked paths before building. Paths in reports are repository-relative. |
| SafeX profile and grammar | Exact SAFEX00 bytes and profile/catalogue ID and digest. The report records the canonical profile identity; it does not derive the language from test outcomes. |
| Independent model | SAFEX05 bytes, model source/support files used by the test, model version/ID set, and source digest of those files. Model code stays independent of production parser/AST/VM and host regex engines. |
| Source oracle and grammar fixture | SAFEX10 bytes, recognizer implementation files, `fixtures/safex-v0/source_tokens.json` bytes, fixture/profile version, mutation-fixture bytes, and their recomputed digests. |
| Subject implementation/API | Production tree for `regex-engine/src/**/*.rs` framed with `warrant-src-v1`; exact package and public API surface exercised (`CheckedPattern::compile`, checked match methods/modes, typed result categories); API/profile version resolved from trusted SAFEX00/SAFEX04 inputs. |
| Harness and test support | Every Rust test/support source file that produces a report or executes a control, with relative path, byte count and raw digest. This set is separate from production source. |
| Cargo inputs | Workspace/subject Cargo manifests, Cargo.lock, Cargo build scripts identified by the selected metadata/build records, explicit feature selection, and every configuration/environment origin listed below. Cargo registry/source checksums identify the locked packages, but do not prove all host/environment inputs to build scripts. |
| Cargo configuration origins | Every `.cargo/config` or `.cargo/config.toml` candidate in the ancestor chain from the actual Cargo working directory through filesystem root, Cargo-home config, and each fixed CLI `--config` argument. Candidate locations come only from the trusted runner/caller environment, never receipt paths. Record canonical origin, whether it is inside the selected commit, exact bytes/digest for file origins, and exact argv values for CLI origins. Record each candidate as absent/present. External present files must be opened under the source/config cap and match a caller-trusted expected digest; an external path that cannot be opened or pinned makes the run `unknown`. A missing caller-required pin or an origin the runner cannot enumerate also makes it `unknown`; ordinary absence of an optional candidate is recorded. Do not pass external origins as Git pathspecs. |
| Toolchain and environment | Actual `rustc -Vv`, Cargo version, host/target, effective feature/flag set and sanitized build-affecting environment. Compare these values to caller-trusted pins, not to values that the receipt asserts about itself. If the selected source tree has no `rust-toolchain.toml` (as the earlier prototype does), a caller-trusted toolchain pin is required; absence means `unknown`. The activation script/toolchain installation and Cargo home may be outside the commit; enumerate fixed external origins and bounded-open/hash required files or executables against caller-trusted pins. Never obtain an external path from the receipt. |
| Executable | Exact test executable path returned by Cargo's `compiler-artifact` JSON record, after validating package ID, target name/kind and containment under the unique target directory; record byte count and streaming SHA-256. Executables have a separate maximum size of 64 MiB each (128 MiB combined for the fixed two-artifact registry), measured on the earlier prototype at about 11.4 MiB and 14.5 MiB. Do not guess a path under `deps/` or trust a path from the child report. |
| Runner/verifier | Version and source digest of the fixed runner/verifier, fixed command ID, exact argv and controlled environment, process exit code, and runner inputs. |
| Harness output | Fresh per-target fragment under a runner-created private temporary directory, byte count, digest and schema version. On Unix, each temporary and staging directory is atomically created with owner-only `0700` permissions before children are written. Unsupported platforms fail closed. Reused, pre-existing, absent, partial, oversized, malformed, or output-mismatched files are invalid. |

Toolchain and Cargo configuration are caller-trusted inputs whether or not the selected tree includes `rust-toolchain.toml` or a root `.cargo/config.toml`. Stable Cargo 1.100 does not provide the unstable `cargo config get --show-origin` interface. The runner must enumerate candidate origins itself, record their actual present or absent state, and pin present external configurations as required by §3. A historical probe or quiet Cargo output does not show every input of a later run.

The probe also measured the currently known input graph: SAFEX00 34,878 bytes; SAFEX05 13,995; SAFEX10 9,443; the source-token fixture 2,270; workspace `Cargo.toml` 40,759; `Cargo.lock` 355,882; subject `Cargo.toml` 435; `BUILD` 1,122; the two SafeX test sources 21,768 combined; test support sources 38,595 combined; production Rust source 7 files/314,843 bytes; and the regex-engine test tree 10 files/89,426 bytes. This is a measured inventory of known direct inputs at the earlier prototype, not a guarantee that Cargo, build scripts or proc macros cannot observe additional files or host state. The runner must recompute its own inventory at the selected head and return `unknown` if required inputs are absent or limits are exceeded.

The exact Cargo target/test registry is fixed in reviewed runner source. It covers the SAFEX10 source-oracle test and SAFEX05 API miter only. Callers cannot add targets, test filters, build scripts, feature flags, or commands through receipt fields. Cargo's machine-readable `compiler-artifact` records are the source for target executable paths; on the the earlier prototype probe, the two selected test binaries appeared under `target/debug/build/regex-engine/<hash>/out/`, demonstrating why the runner must consume Cargo's `executable` field rather than reconstructing a conventional path.

A successful `--no-run --message-format=json` probe on the earlier prototype returned 31 JSONL records and exposed both selected targets. It used the package BUILD test-profile overrides and an isolated target directory. The probe compiled test executables but did not execute the source oracle or semantic miter. Its output only establishes that Cargo exposes those artifacts through JSON on this pinned environment.

Hashes detect accidental substitution and bind observed objects together; they do not establish who selected those objects. The expected profile and claim files are reviewed inputs. Build scripts, proc macros, compiler internals, host state and other ambient inputs remain trusted assumptions unless separately instrumented. This is not a hermetic-build proof. Local receipts are unsigned; signed CI provenance is separate work.

The first implementation must use a bounded source/config inventory. Limits: at most 4,096 inventoried source/config files; each selected source/config file at most 4 MiB; total selected source/config bytes at most 32 MiB; at most 256 external configuration/environment origins. These caps do not apply to test executables: only the two fixed artifacts may enter the artifact inventory, each capped at 64 MiB and hashed incrementally without loading it into memory. Do not recursively inventory the whole Cargo target directory. Optional candidate paths are recorded as absent/present; only a missing required pin or unreadable present input is `unknown`. Exceeding a cap, an unknown candidate origin, or an unreadable required input yields `unknown`, never truncation or an assumed absence.


## 4. Harness fragments and bounded reports

Each actual test target emits its own machine-readable fragment: one source-oracle fragment and one semantic/API-miter fragment. The source/miter loop writes the counters it observes; the runner does not fill in semantic counts. Child fragments say only that their loop completed or stopped with a categorized outcome. A child fragment **cannot assert its own process exit status**; the runner envelope records the observed executable exit code independently.

Use a closed, versioned JSON schema. Reject duplicate/unknown keys, noncanonical numbers, missing fields, trailing data, invalid UTF-8, excessive depth/entries/strings, and oversized files before unbounded allocation. Concrete caps for the initial format:

- each child fragment: 256 KiB; complete runner envelope/receipt: 1 MiB;
- JSON nesting depth: 16; total values/object members/array items: 4,096 per file;
- JSON string spelling: at most 16 KiB of raw UTF-8/escape bytes, checked while scanning; decoded UTF-8 value: at most 4,096 bytes, checked lexically before serde allocates it. Paths remain at most 1,024 decoded bytes; digest: exactly 64 lowercase hex digits;
- bounded mismatch/diagnostic witnesses: at most 16 per fragment and 64 in the envelope; each witness is at most 4 KiB; a truncation count is required if more exist; and
- captured stdout/stderr: retain at most 64 KiB prefix plus 64 KiB suffix per child, plus total byte count and a streaming digest over all bytes.

The machine report is aggregate, not a 500k-row transcript. It records actual counters by fixed category, exact per-construct counts, control IDs/outcomes, ordered row-identity and outcome digests, a bounded set of failure witnesses, and explicit omissions. The **row-identity/domain digest** uses a domain-separated canonical identity encoding (`SAFEX12-row-identities-v1`, target ID and profile ID). The verifier independently enumerates the expected finite domain from the trusted fixture/model inputs, computes this digest, and compares it with the harness fragment; it need not trust a child-supplied digest as the expected domain. Separately, the **observed outcome digest** uses `SAFEX12-row-outcomes-v1` and binds each canonical row identity to its observed canonical outcome tag/data in actual iteration order, using length-prefixed bytes; raw free-form error strings are not digest input. The verifier validates the outcome digest's format, domain labels, counters and fragment/runner linkage but does not rerun the semantics to recompute it. This digest is evidence emitted by the source-bound trusted harness, not independent proof of semantic results or row coverage. The canonical encodings/versions are fixed with the schema; the claim still relies on reviewed harness code and verifier domain/counter checks.

The report schema separates expected domain constants from observed counters. Test code may assert reviewed finite totals, but serialized counts and digests come from the iterators/loops that generated and executed rows. A literal must never stand in for an observed count, outcome, refusal, mutation result, or process status. The verifier compares observed counts and IDs, plus the independently recomputed row-identity/domain digest, with the finite domain derived from trusted profile/model/fixture sources. It does not independently recompute semantic outcomes from the observed outcome digest. If a loop stops early, it emits incomplete counters if possible; panic/process abort with no fragment is `unknown`/incomplete, never a passing empty report.

A child fragment includes:

```text
schema = "safex-target-report-v1"
target_id = one fixed registry ID (source-oracle-v1 | semantic-miter-v1)
profile_id + profile digest
fixture/model/domain identities used by this target
actual loop counters and per-category outcomes
ordered row/outcome digest and encoding version
bounded witnesses and witness_truncation_count
loop_state = finished | stopped(resource/error category)
explicit omissions for this target
```

Only the outer runner envelope contains command/exit status and the two child-fragment identities/hashes. It may add fixed control-run records. No child field can set top-level `verified-bounded`.

### 4.1 Source-oracle loop

The source fragment identifies the SAFEX10 finite source fixture/profile and records:

- source-token sequence attempts, unique concatenated source count, and per-token/per-construct-ID counters emitted by the actual enumerator;
- actual recognizer outcomes by accepted, invalid-syntax, unsupported-construct and recognizer-resource-limit categories;
- actual public compiler outcomes by compile success, matching rejection class, typed resource refusal, or unexpected error; and
- ordered sequence-identity/outcome digest covering each fixture sequence exactly once, including aliases if a later fixture contains them.

The fixed baseline is 65,641 sequence attempts for token sequences of lengths zero through three. The report records an observed count; the verifier recomputes the expected domain count from the trusted fixture. No per-sequence row JSON is emitted. Any recognizer limit, unexpected public resource refusal, missing sequence, mismatch, unknown category, or stopped loop makes the source fragment incomplete/failed under the expected profile; it is not grammar agreement.

### 4.2 Semantic/API miter loop

The semantic fragment identifies the SAFEX05 reference semantics and finite domain: AST grammar/cost bound, alphabet, input length bound, source rendering rules, modes and construct IDs. It records actual:

- AST enumeration/source emission attempts and per-ID AST counts;
- unique AST/input identities;
- model evaluation counts and ordered row/outcome digest;
- public compile attempts and typed compile outcomes;
- public full-match/search calls and typed match outcomes; and
- comparisons, agreements, mismatches, errors, and resource refusals.

The reviewed bounded domain has 4,329 unique typed AST values and 57 inputs (246,753 AST/input pairs and 493,506 mode evaluations). The fragment counters come from the executed loops; the verifier compares them to the exact SAFEX05/model files. Distinct AST values rendering to identical source stay distinct rows when SAFEX05 requires one compile attempt per AST. Compiler/runtime errors, resource exhaustion, missing comparisons or panic cannot be omitted or reclassified as a pass. No per-row transcript is required; ordered aggregate digest plus bounded witnesses is the report format, under the trusted-harness limitation above.

### 4.3 Mutation controls

Controls are in a reviewed, fixed runner registry, never selected or defined by a receipt. Each control record has stable control ID, fixed input/mutant identity, target suite/row, observed result, expected discriminator and bounded failure witness. At minimum:

- each SAFEX05 oracle semantic mutant (boolean inversion, dropped final scalar, alternation intersection, truncated repetition) disagrees with a required row;
- one production-path semantic fault at the public API is detected by a named discriminator in a detached source-mutation worktree;
- tampered identity/count/digest/report outcomes, missing/stale/oversized fragments, wrong artifact, wrong fixed argv/config/toolchain, nonzero exit, unexpected resource refusal, unknown category, empty work list and omitted controls are rejected at their intended validation boundary.

Source mutations run only in a detached worktree at the exact reviewed base commit with a distinct Cargo target directory. Retain source and binary digests, expected discriminator and observed failure status. The clean source worktree and positive receipt remain unchanged. A mutated run is never substituted for the unmutated result.

Control verification fixes the semantic-control argv to `--exact fixed_semantic_mutants_have_public_api_discriminators --nocapture` and requires exit zero plus bounded stdout/stderr byte counts and valid digests. The production source mutant argv is fixed to `--exact checked_api_matches_the_pinned_bounded_domain --nocapture`; its expected test-harness failure exit is 101 and its actual stderr must contain the fixed discriminator `SafeX miter mismatches were observed`. Verify checks the same exact argv/exit/witness metadata and bounded output counts/digests. It derives the expected mutated-source SHA-256 by applying the one registered source rewrite to the caller-pinned, clean runtime source; a receipt-provided digest is never its own expected value.

Mutation fixtures preserve valid surrounding syntax and assert the intended failure category. A malformed receipt rejected before the intended count/source/API check does not prove that later check works. All controls are registered by reviewed runner source, with exact expected count and arguments; receipt fields cannot add or remove controls.


## 5. Runner and run receipt

The runner has two fixed operations: `run` the registered bounded suites, and `verify` a run receipt. It never accepts an executable path, shell command, test filter, feature list, or argument vector from receipt content. Test targets, exact test filters/argv, Cargo flags, control IDs, and environment allowlist are constants in reviewed runner source. The runner invokes processes with argument arrays and `shell=false`.

A positive `run` follows this order:

1. The caller selects a full Git commit object ID and closed profile ID. Validate the commit and ensure selected source/build inputs match it; refuse dirty, missing or untracked selected inputs.
2. Recompute the measured input inventory and identities in §3. Discover Cargo config candidates from the actual Cargo cwd through filesystem root, Cargo home and fixed CLI `--config` entries. Compare every required toolchain/config value with the caller-trusted pin; absent/unreadable/unexpected required origins produce `unknown`.
3. Query toolchain metadata using only the fixed trusted `rustc` and Cargo executables. Record bounded `rustc -Vv` and `cargo -V` output, target, package/target/features from Cargo artifact records, exact BUILD-derived profile overrides, config origins and sanitized environment. These are observed metadata, not self-authenticating statements.
4. Build only the two fixed targets with the reviewed argument vector derived from the regex-engine BUILD profile: `cargo test --locked -p regex-engine --no-run --message-format=json --test safex_language_conformance --test safex_source_language` plus its fixed profile `--config` overrides. Do not execute the shell text in BUILD. Parse JSONL with a 4 MiB total output cap, 64 KiB per-line cap, 4,096-record cap and the report string/depth limits. Accept only `compiler-artifact` records whose package ID, target name/kind, source path and feature set match the fixed registry. Require exactly one executable per expected target, a regular non-symlink executable contained within the runner's unique target directory, and a successful `build-finished` result. Refuse missing, duplicate, extra, wrong-target or malformed records. The `executable` path in Cargo's record is authoritative; do not construct a path from conventions.
5. Hash those exact executables, then execute only those exact Cargo-produced files with fixed argv and controlled environment. Each test target writes its own fresh child fragment at a new runner-created path. Child loop state and process exit status remain separate fields.
6. Capture bounded output prefixes/suffixes plus full byte counts/digests, exact argv, exit code, binary identity, child-fragment identity and all inputs. The runner envelope has one source-oracle record and one semantic-miter record. A target is complete only when its loop fragment is finished, the expected counters/digests validate and its process exits zero. Expected-failure mutation controls are recorded separately from the positive run.
7. Verify the fresh envelope against the caller-selected commit/profile. Only success from both child targets and verifier yields `verified-bounded`. Any failed identity, incomplete loop, test failure, refusal, missing control or nonzero positive-run exit yields `unknown`, `incomplete` or `failed` with a stable reason code. No successful subset can yield a positive receipt.

On Linux, child stdout/stderr use nonblocking pipes polled by the runner thread; the runner creates a dedicated process group and never leaves pipe-reader threads detached. A direct child that exits while a descendant retains a pipe is given 250 ms to drain, then only that command's process group is killed; pipe cleanup has a further 2-second bound. A process timeout kills the same group and reaps the direct child. If the group or inherited pipes do not close within the cleanup bound, return `unknown`. On platforms without this process-group/nonblocking-pipe implementation, return `unknown` before running a command rather than claim equivalent hard bounds.

The outer receipt schema is `safex-run-receipt-v1`. It contains the complete §3 identity table, fixed command ID/argv and sanitized relevant environment, Cargo artifact identities, one source-oracle child fragment, one semantic-miter child fragment, control records, actual process statuses, bounded output metadata and bounded failure witnesses. It never rewrites a child count, verdict, categorized outcome, digest or omission. The runner recomputes the envelope's aggregate status; no report field can set it directly.

### 5.1 `verify` process boundary

`verify` never invokes Cargo, rustc, a test executable, a build script, a hook, a shell, or a command named by a receipt. It parses bounded data, recomputes file hashes, validates receipt/fragment agreement, compares identity values to caller-trusted pins and returns a stable result.

If source-tree identity requires Git metadata, the only permitted child processes are these fixed, read-only Git commands, built from the trusted caller's full commit SHA and the fixed registry of selected **in-repository** source/build paths (never receipt arguments or external config/toolchain paths):

1. `git -c core.fsmonitor=false -c diff.external= -c core.hooksPath=<fixed-empty-dir> rev-parse --verify --end-of-options <caller-commit>^{commit}`;
2. `git --no-pager -c core.fsmonitor=false -c diff.external= -c core.hooksPath=<fixed-empty-dir> diff --quiet --no-ext-diff --no-textconv <caller-commit> -- <fixed-in-repository-pathspecs>`; and
3. `git --no-pager -c core.fsmonitor=false -c core.hooksPath=<fixed-empty-dir> ls-files --others -- <fixed-in-repository-pathspecs>`.

Invoke directly without a shell. Start from a minimal environment that removes every inherited `GIT_*` variable (including repository/index/object-directory overrides), then set only fixed `GIT_CONFIG_NOSYSTEM=1` and `GIT_CONFIG_GLOBAL=<fixed-empty-file>` values. Disable pager, external diff/textconv and fsmonitor helpers in the fixed commands; use an empty hooks directory. Do not run checkout, fetch, reset, hooks, external diff, textconv, fsmonitor, or other Git commands. Each command has a fixed 5-second timeout, 1 MiB stdout/stderr caps, exact expected exit-code handling and no receipt-derived flags. A nonzero/unexpected status, timeout, output cap or unresolved Git path yields `unknown`. Pathspecs cover only selected files within the repository. External configuration/toolchain origins are separately enumerated and bounded-open/hashed against caller-trusted pins; they are never passed as Git pathspecs. No receipt path is appended. If an implementation can verify committed Git blobs without subprocesses using an existing trusted utility, it may do so while preserving the same restrictions.

Toolchain values in a receipt are compared to caller-trusted toolchain pins; `verify` does not run `rustc` or Cargo to authenticate those values. A local unsigned receipt therefore records what the fixed runner observed, not a cryptographic attestation that the toolchain actually executed. Cargo build scripts and proc macros may observe host state outside the measured inventory; this spec does not claim to hermetically enumerate or constrain them.

All JSON and file reads obey the byte, entry, string, depth and path caps in §§3–4. Reject symlinks, path escapes, unexpected required-input files, and any output not created fresh under the runner's private temp directory. Unix temp and staging directories must be created atomically with mode `0700`; platforms without an equivalent secure create operation fail closed. Receipt fields cannot redirect reads or create paths.


## 6. Outcome categories and drift behavior

Use a closed status vocabulary that distinguishes:

- `verified-bounded`: all expected identities match; all required loops, rows and controls ran; every required outcome agrees; and the exact child commands exited successfully;
- `incomplete`: a run did not finish, a report or control is missing, a resource refusal occurred where not expected, or the work list was empty;
- `failed`: a semantic mismatch, unexpected acceptance/rejection, mutation escape, malformed output, build/test failure, or verifier control failure occurred; and
- `unknown`: expected inputs cannot be established (missing source, caller-trusted toolchain pin, discovered Cargo config origin, malformed/unavailable fixture, unresolved identity, unsupported execution environment, exceeded input/report cap, or unavailable fixed Git query).

Only the first is a positive bounded result. The report records errors rather than converting them to empty results, `false`, `skip`, zero counts or success. `unknown` is not clean; `incomplete` is not pass; `failed` retains the intended failure witness. A resource refusal has its own count/category and follows the expected profile's policy; it is never folded into a syntax-rejection count.

Any tracked input change, generated harness change, runner/verifier change, dependency lock update, toolchain/config/feature change, binary change, argv change, fixture/model/profile change, report modification, missing output, or process failure invalidates the old receipt. Re-run from the new trusted committed input set. Do not repair a stale receipt by editing hashes or expected counts.

## 7. VER alignment and assurance status

This slice follows VER04h's generated-run manifest and fail-closed report conventions: counts/verdicts originate in the executed run; unknown IDs, count mismatch, uncovered rows, stale source/spec, and non-pass outcomes fail. It reuses the spirit of VER04i's explicit `binding_sha256`, `source_sha256`, runner and toolchain identities, without implementing the polyglot corpus/runner layer.

It does not emit a VER04h proof manifest, Warrant assurance row or VER31 tier. Until a future independently reviewed mapping is approved, the result is a standalone local bounded-conformance receipt. In particular, no `proved`, `bounded(K)`, `discharged`, `release-ready` or language-certified label is introduced. Existing `UnknownEvidence`, `UncoveredClaim`, `EvidenceMismatch`, `StaleEvidence` and `not-live` rules remain authoritative for any separate VER report.

The following remain explicitly open: SAFEX00 grammar completeness beyond the named fixture, SAFEX05 bounded model coverage beyond its finite domain, source-to-semantics proof, WD-009 obligation/source binding, resource-meter soundness, local host trust and signed provenance, additional callers/features, other languages, and Text-v2.

## 8. Acceptance criteria for a later implementation

1. Specification identity, source/profile/model/fixture/build/toolchain/binary/runner identity, report schema, fixed target/argv and status vocabulary are tested as closed contracts.
2. Source and semantic targets emit separate bounded aggregate fragments with actual loop counters, categorized outcomes, ordered row/outcome digests and bounded witnesses; child fragments never assert process exit.
3. The verifier reconstructs identities/domain counts and the ordered row-identity digest from trusted inputs, rejects dirty selected paths, unknown fields/categories, missing rows, changed omissions and any drift, and enforces all JSON/file/output caps. The observed outcome digest is linked to the source-bound harness fragment and runner, but is not treated as independently recomputed semantic proof.
4. Cargo `--no-run --message-format=json` exposes exactly the fixed test executables; the runner validates and uses Cargo-reported executable paths and hashes. Verify runs no build/tests and only the fixed, bounded, read-only Git query allowlist; receipt data cannot execute commands or redirect reads.
5. A fresh unmutated positive run records actual report/output/binary hashes, exact args and zero exit status, then passes the independent verifier.
6. Each negative control in §4.3 reaches its intended validation boundary and fails with its specific reason; malformed controls do not accidentally pass by failing earlier.
7. Source mutants execute in an isolated detached worktree with a distinct target directory; the clean checkout and positive receipt remain unchanged.
8. Positive and negative evidence is reviewed at the exact same source head and profile. If P0 source conformance or public API/miter is red/unresolved, no positive receipt is emitted.
9. Report wording states the precise bounded domains, observed counters/digests, categories, resource outcomes, controls, config/toolchain assumptions and omissions; it makes no unbounded semantics, hermetic-build or release claim.
10. Independent exact-head security review covers runner trust boundaries, file/path handling, command selection, structured report parsing, identity recomputation, mutation isolation, and fail-closed error paths before publication.

## 9. Implementation limits and order

Implement only after this contract is reviewed. The smallest expected code footprint is:

- add report emission at the existing SAFEX05 and SAFEX10 harness loop boundaries;
- add one Rust runner/verifier entry point using existing repository hashing/build/process utilities where suitable; and
- add direct positive/negative tests for the report parser, verifier and fixed runner contract.

No public regex-engine API change is implied. No changes to Warrant grammar, Warrant evidence generator, the regex parser/runtime, test domains, canonical construct IDs, or the assurance-report package are part of this spec. Hashing the measured file inventory does not make Cargo/build-script execution hermetic: dependency build scripts, proc macros, compiler internals, toolchain installation and host state remain explicitly trusted assumptions. If a chosen existing utility cannot supply an identity named above, the implementation must return `unknown` or propose a separately reviewed narrow change; it may not weaken the identity requirement silently.
