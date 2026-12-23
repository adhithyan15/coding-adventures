# KILN22 — Leaf-package pilot: `typescript/lz77` builds on Kiln with plugins, without BUILD files

Status: **draft for owner review.** Specification only; no code lands with it.
The trust rule of §6 is **pending owner confirmation** (§13, Q1).

File and line citations are to `origin/main` at `dd583163548`.

## 1. Intent

### 1.1 The owner's words

> "keep going with the loop. We can start with a leaf node package in
> TypeScript and start from there rather than with something like IIR. It is
> way too entrenched. Start with the leaf nodes. Prove out that we are able to
> get Kiln plus plugins to avoid rebuilding things. You can start removing the
> BUILD files out so that go build tool no longer knows about it"

On the record of what already ran:

> "The append only changelogs should store hashes of files and that is how we
> figure out what has changed or not changed across runs."

On the bar every pilot package must meet:

> "Please also make sure that for any packages you do choose, we meet and
> exceed the VER backlog and prove out to the best of our abilities that CWE
> classes are not possible or they are very difficult to exploit."

### 1.2 Decisions this spec implements

| # | Decision |
|---|---|
| P1 | The pilot package is [`typescript/lz77`](../packages/typescript/lz77/README.md) |
| P2 | A minimal slice of the [KILN17](KILN17-plugin-pipeline.md) plugin core plus an npm/TypeScript plugin. Kiln itself never learns npm or TypeScript |
| P3 | An action is skipped only on Linux, only when its reads are traced and nothing it read changed. An undeclared read is an error. macOS and Windows always run everything |
| P4 | The package's committed, append-only change log stores the content hashes of each action's input files. It is the only record across runs: no external cache, no ledger store |
| P5 | The package climbs the [VER00](VER00-verified-shipping-program.md) §3 ladder, with per-class CWE evidence. No rung is reported passed when it was not run |

### 1.3 The constraint that outranks the rest

**CI keeps testing lz77 at every commit of this migration, and a missing check
never reads as a pass.** Where a choice is between saving time and keeping
that property, this spec keeps the property.

## 2. Where things stand

### 2.1 The package

| Fact | Value |
|---|---|
| In-repo dependencies / dependents | none / none |
| Dev dependencies | `typescript`, `@types/node` |
| Sources | `src/index.ts`, `src/lz77.ts` |
| Tests | `node --test` over `tests/lz77.test.ts`, `tests/hostile_headers.test.ts` |
| BUILD | `npm ci --quiet`, `npm run build`, `npm run test:coverage` (80% line gate) |
| Platform overlays | none, so Windows and macOS run the same `BUILD` |
| `required_capabilities.json` | **absent** |
| Published | no `typescript/lz77` release tag; the npm registry answered 404 on 2026-12-23 |

### 2.2 Kiln today

- The only native planner reads a `BUILD` file marked `kiln 1`
  (`code/programs/go/kiln/nativeplan.go:111-142`). It refuses platform
  overlays and unmarked files, so it cannot plan a BUILD-less package.
- The native execution profile admits only static ELF tools: `PT_DYNAMIC` and
  `PT_INTERP` are refused (`nativebuild_linux_amd64.go:1212,1252`;
  [KILN05](KILN05-native-bootstrap.md):152-153). **Node is dynamically linked**,
  so it cannot enter that profile.
- `ci/declared_package.py` is the [KILN07](KILN07-changelog-package-pilot.md)
  adapter, bound to `go/bitset`.
- `internal/sandbox`, `internal/traced` and `internal/record` implement
  [KILN04](KILN04-traced-read-sets.md) tracing and recording;
  `internal/ledger` holds its store. KILN04 records only on trusted forced
  full builds (line 152).
- There is no plugin, hook or step code. KILN17 is a draft.

So the pilot needs a new, small execution path. It does not widen the KILN05
native profile.

## 3. The plugin boundary (P2)

### 3.1 What the core knows and what the plugin knows

| Core (`kiln`) | npm plugin (`code/kiln/plugins/npm`) |
|---|---|
| tracked files, content hashes | what `package.json` and a lockfile mean |
| replay of the change log | which argv a rule name such as `ts-build` means |
| staging, running argv, tracing | how to read a test runner's output |
| records, the skip rule, the report | which paths Node or `tsc` probe by habit |

The core handles only paths, bytes, argv, environment pairs and digests.
Acceptance: a test fails if any core package contains the string
`package.json`, `npm`, `tsc` or `typescript` in a non-test Go file.

### 3.2 The smallest interface

The SDK is `code/packages/go/kiln-plugin`, the path KILN17 §7.2 names. Plugins
are Go, compiled in, assembled explicitly in Kiln's `main`: no `init()`, no
global registry.

```go
// Pack is pure: every method gets all of its input as bytes and returns values.
type Pack interface {
    Describe() Description                        // name, version, rule names
    Claim(files FileList, read Reader) (Claim, bool) // is this directory mine?
    Expand(decl Declaration, read Reader) (Fragment, error)
    Judge(action Action, result Result) (Verdict, error)
}
```

- `Reader` serves only files that are in the tracked listing of the candidate
  directory or are declared inputs.
- A `Fragment` is a list of actions: `{name, rule, kind: fetch|exec, argv, env,
  inputs, absent, uses, outputs, network}`.
- `Judge` turns an exit status and captured output into
  `{passed, tests, failures, line_coverage}`. Parsing test output is
  language-specific, so it lives in the plugin. An output it cannot parse is a
  failure, never a pass.
- The core runs every argv without a shell. `tsc` and `npm` are started as
  `node <script.js>`, which works on Windows without `.cmd` shims.

### 3.3 Mapping onto KILN17's hooks

| Pilot step | KILN17 hook (§4.2) | Pilot's implementation |
|---|---|---|
| discover | `discover` | Core lists the directories named by ownership markers (§7.2). No whole-repo discovery |
| claim | `claim` | `Pack.Claim`: exactly one pack, else an error |
| declare | `declare` | Core replays the log's `@actions:` keys (VER37 §8.2 shape) |
| expand | `expand` | `Pack.Expand` supplies argv and tool pins for each declared rule |
| run | *no such hook* | KILN17 has `exec` steps run by the core. The core runs them |
| verify | `verify` | Property, fuzz, bounds, benchmark and audit actions. They add actions and no edges into existing ones |
| judge | part of each `exec` step's evidence | `Pack.Judge` |

`assure`, `gate`, `cutoff`, `export`, `render`, `extend`, the memo and the CAS
are not built.

### 3.4 Declarations come from the change log

The owner decided that a package's inputs and outputs are derived from its
append-only log, with no static registry. lz77 therefore declares its actions
in `CHANGELOG.d/kiln-<sha256>.json` shards of the
[KILN07](KILN07-changelog-package-pilot.md) `kiln-change/1` format, using the
`@actions:action:<name>` keys proposed by VER37 §8.2 (draft, PR #22565; not on
`main`). Per-key predecessor chains, `null` tombstones and
[KILN12](KILN12-change-checkpoint-descriptor.md) compaction apply unchanged.

```json
{"key":"@actions:action:unit","previous":[],"value":{"rule":"ts-node-test",
 "inputs":["src/**/*.ts","tests/lz77.test.ts","tests/hostile_headers.test.ts",
           "tsconfig.json","tsconfig.unit.json","package.json","package-lock.json"],
 "uses":[],"outputs":["dist-unit/**"],"why":"Unit tests with the 80% line gate."}}
```

The Go replay is checked against `ci/change_shards.py` with golden vectors,
including forked tips, missing predecessors and tombstones.

### 3.5 The actions

| Action | Kind | Runs | Inputs (beyond `package.json`, `package-lock.json`) | Slice |
|---|---|---|---|---|
| `install` | fetch | `npm ci` | nothing else | 1 |
| `build` | exec | `tsc` | `src/**`, `tsconfig.json` | 1 |
| `unit` | exec | `tsc` then `node --test` with coverage | `src/**`, the two unit test files, `tsconfig*.json` for unit | 1 |
| `integration` | exec | public-export tests against `dist/` | `src/**`, `tests/integration.test.ts`, its tsconfig | 4 |
| `property` | exec | property suite | `src/**`, its test and tsconfig, `typescript/pbt` sources | 4 |
| `fuzz` | exec | fuzz campaign | `src/**`, its test and tsconfig, `typescript/fuzz` sources | 4 |
| `bounds` | exec | counted-work assertions | `src/**`, its test and tsconfig | 4 |
| `bench` | exec | counts and reported timings | `src/**`, its program and tsconfig | 4 |
| `audit` | exec | capability and CWE analyzer | `src/**`, `required_capabilities.json`, analyzer sources | 4 |

Each test action gets its own tsconfig with an explicit `files` list.
Today `tsconfig.test.json` includes `tests/**/*.ts`, so compiling the unit
tests would read every other suite and join their keys together.

`install` is the only action with network access. It is never skipped or
recorded; it runs when at least one other action runs.

## 4. Running an action

1. **Stage.** The core copies the action's declared inputs, and nothing else,
   into an empty work root, at their repository-relative paths
   ([KILN00](KILN00-kiln-build-system.md) §9.2). A README that is not an input
   is not there. This applies on all three operating systems.
2. **Environment.** Empty except what KILN00 §9.3 allows, plus the rule's pairs.
   `UV_USE_IO_URING=0`, so file operations are ordinary system calls a tracer
   can see.
3. **Tools.** Node and npm versions are pinned in the rule. `node --version`
   and `npm --version` must equal the pins, or the run fails. The repository
   pins `22.23.5` in `mise.toml:25` and `ci.yml`.
4. **Trace (Linux amd64).** Every `exec` action runs under the KILN04 tracer.
5. **Judge.** `Pack.Judge` produces the verdict.

### 4.1 How Node, a dynamic tool, is admitted

Not through KILN05. The pilot profile admits it the way KILN04 §5.3 admits
host tools:

| Read is under | Allowed because |
|---|---|
| the work root: a declared input, a declared-absent path, `node_modules` from `install`, the action's own outputs and tmp | declared |
| the Node installation directory | a `tool` root, identified by the pinned version |
| `/usr`, `/etc`, `/lib*`, and KILN04's ephemeral `/proc` and `/sys` entries | an `image` root: the runner image |
| anything else | `KILN_UNDECLARED_READ`, the action fails |

A probe for a missing file is an observation too. Node and `tsc` look for
`package.json`, `tsconfig.json` and `node_modules` in parent directories; the
rule lists those as `absent` inputs. A probe for any other undeclared
repository path is an error. A network call in an `exec` action, an incomplete
trace, or a write outside the outputs and tmp fails the action.

This gives **verified declarations, not hermeticity**. The shared libraries of
the runner image are not part of any key. The level claimed is at most
KILN18's H1; H2 is not claimed.

## 5. When an action may be skipped (P3)

```text
skip(a)  =  event is pull_request
        and host is Linux amd64 with a qualified tracer
        and the diff touches nothing under the engine paths
        and digest_head(a) is recorded in the log ON THE BASE BRANCH
        and digest_head(a) is not revoked
```

**Engine paths:** `code/programs/go/kiln/**`, `code/packages/go/kiln-plugin/**`,
`code/kiln/**`, `.github/**`. A pull request that changes how actions are run
skips nothing.

Everything else runs: pushes to `main`, scheduled runs, dispatches, macOS,
Windows, and any run where the log cannot be read. A push to `main` is already
a forced full build (`ci.yml:47`).

## 6. The change record (P4)

### 6.1 Format

The log is `code/packages/typescript/lz77/CHANGELOG.d/`, committed with the
package. It gains a `_meta.md` and three kinds of JSON file. `CHANGELOG.md`
stays.

| File | Schema | Meaning |
|---|---|---|
| `kiln-<sha256>.json` | `kiln-change/1` | declarations (§3.4) |
| `kiln-run-<digest>.json` | `kiln-run/1` | the input files of one action in one state |
| `kiln-revoke-<sha256>.json` | `kiln-revoke/1` | a digest that must no longer cause a skip, and why |

A run record holds `package`, `action`, the action definition (`rule`,
`rule_version`, argv, env, input patterns, outputs), the pinned tool versions,
and `files`: a map from repository-relative path to the SHA-256 of the git
blob's bytes, or `null` for a declared-absent path. Hashing blob bytes avoids
line-ending differences between hosts. The file is canonical JSON with no
timestamp, host or author, and **its name is the SHA-256 of its bytes**. That
digest is `digest(a)`.

A record is the complete state of one action, not a delta. So records have no
predecessor chain, cannot fork, and are matched by set membership.

### 6.2 The trust rule (pending owner confirmation)

1. **CI recomputes the hashes on the head.** Head is the tree CI tests (the
   merge commit of a pull request); base is its first parent. For each action:
   - if `digest_head ≠ digest_base`, the head log must contain
     `kiln-run-<digest_head>.json`, or the build fails `KILN_RECORD_STALE`;
   - every record the pull request adds must equal the `digest_head` of some
     action, or the build fails `KILN_RECORD_MISMATCH`;
   - no record present on base may be edited or deleted, or the build fails
     `KILN_RECORD_REWRITTEN`.
2. **The skip decision compares the head's per-action input hashes with the
   log as it is on the base branch.** The pull request's own records never
   cause a skip. Its revocations do count, because they can only cause runs.
3. **Equal hashes mean the action was tested when those inputs merged.**

Rule 3 holds by induction: a record reached base through a pull request whose
gate computed the same digest, and either ran the action and passed or matched
an older base record. A record states **which files were in the state**; the
gate, not the record, states that it passed. A forged record fails rule 1,
because it does not match the files.

### 6.3 Writing a record

```console
kiln pilot record typescript/lz77    # writes records for changed actions
kiln pilot check  typescript/lz77    # rule 1, exactly as CI runs it
```

People never write or hash a record. `record` also deletes records that are
absent from base and match no current action (left over from earlier commits
of the same branch). It does not run tests and proves nothing by itself.

### 6.4 Parallel pull requests

Each record is its own file named by its content, so two branches never edit
the same file. Identical states produce identical files.

Two pull requests can still combine into a state neither one tested:

```text
base: src=S0 test=T0        PR A: src=S1 test=T0   records unit(S1,T0)
                            PR B: src=S0 test=T1   records unit(S0,T1)
main after both: (S1,T1)    no record matches, so unit RUNS
```

If B's checks run after A merges, rule 1 fails B as stale and B re-records.
If both merge on older checks, the main push runs the combined state, and
later pull requests find no record for it and run it. A missing record only
costs time.

### 6.5 When main's gate did not run an action

The log cannot say what `main` did, because there is no outside record. So:

| Situation | Effect |
|---|---|
| First adoption, or no record for a state | the action runs |
| A state made by combining merges | the action runs (§6.4) |
| Main's run was cancelled or never started | pull requests may skip on the merged record; the pull-request gate had run it |
| A red pull request was merged by an administrator, or a flaky pass | **the record is on base and wrongly allows skips.** Main's forced push build or a scheduled build turns red. Someone runs `kiln pilot revoke <digest>` and merges it |

The last row is a real window. See §13, Q2.

### 6.6 Tombstones and compaction

- Declarations use KILN07 `null` tombstones and KILN12 compaction as written.
  Neither spec is edited.
- A run record is never tombstoned. A revocation withdraws a digest.
- **The pilot deletes nothing.** KILN07 (line 69) leaves history deletion to a
  later spec. That spec may drop run records whose digests are not current;
  losing one costs a re-run. It must never drop a revocation while a record it
  revokes can still be restored.
- Growth is one small file per changed action per pull request. lz77 has few
  files, so this is acceptable for a pilot and not for the repository (Q3).

### 6.7 Toolchain and lockfile

The Node version, npm version and `package-lock.json` are inputs of every
action: the versions through the record's tool pins, the lockfile through
`files`. Changing any of them changes every digest. The runner image is not an
input, because a developer's machine cannot compute it (Q4).

## 7. Ownership: who builds the package

### 7.1 States

[KILN18](KILN18-hermetic-verified-roadmap.md) §9.1 (lines 934-960):

| State | `BUILD` | Who gates |
|---|---|---|
| legacy | present | Go build tool. No marker |
| shadow | present | Go build tool; Kiln also runs and compares |
| native | present | Kiln; the old tool still runs it |
| retired | **absent** | Kiln only |

### 7.2 The marker

`code/kiln/owners/typescript/lz77.json`, one file per package, so two
migrations never conflict:

```json
{"schema":"kiln-owner/1","package":"typescript/lz77","state":"shadow",
 "required_actions":["install","build","unit"]}
```

Rules, checked by the Go build tool's `-validate-build-files` pass, which runs
on every pull request:

1. The marker is added to `.github/CODEOWNERS`. The gate reads it from base.
2. The packages Kiln must run are the **union** of markers on base and head,
   and their actions the union of `required_actions`. A pull request cannot
   add a marker its own gate does not run, or drop one silently.
3. States move one step per pull request. Removing a marker or a required
   action is a separate, listed change.
4. `retired` with a `BUILD*` file fails. Any other state without one fails.
5. A marker naming a directory with no `package.json`, or a package with no
   replayable declarations, fails as stale.
6. While any marker exists, `ci.yml` must define the `kiln-pilot` job, list it
   in `ci-gate`'s `needs`, give it no `if:`, and require its result to be
   exactly `success`.

`code/BUILD-EXEMPTIONS` is **not** used. An `EXCLUDED` or `PENDING` line
silences the check; a marker moves it to another gate.

### 7.3 What else knows about BUILD files

| Place | Today | Change at the flip |
|---|---|---|
| `build-tool/internal/validator/package_roots.go:345`, called at `main.go:2140` | a source-bearing root with no `BUILD` is an orphan | accept a root only when its marker is `retired` |
| `code/scripts/npm_lockfiles.py:258-268` | the "lockfile missing" check covers directories whose `BUILD` runs `npm ci` | add marked packages to that set |
| `.github/workflows/publish.yml:345-354` | a TypeScript release reads and runs `BUILD` | a release of a `retired` package is **refused** with a message, until a follow-up makes publish run Kiln with no skipping |
| `code/scripts/portfolio_stats.py:175` | counts files named `BUILD` | no code change; the figure drops by one and the snapshot is refreshed |
| build tool change detection | maps changed paths to packages | slice 5 must show that a change under lz77 neither rebuilds everything nor goes unnoticed |
| `code/specs/data/ci-package-durations.json` | has a `typescript/lz77` entry | removed |

## 8. The CI job

`kiln-pilot` in `ci.yml`:

- no `if:`, matrix `ubuntu-latest`, `macos-latest`, `windows-2025`, the labels
  the build matrix uses (`ci.yml:585-587`);
- in `ci-gate`'s `needs` (`ci.yml:7611`);
- **not** added to the roll-up loop that accepts `success|skipped`
  (`ci.yml:7761`). It has its own case accepting only `success`.

It writes a `kiln-pilot-report/1` and fails unless: at least one package was
planned; every required action is listed as `passed` or `skipped` (with the
matching record digest); and every `passed` test action ran more than zero
tests. A missing, unknown or `not-run` status fails.

Per [VER00](VER00-verified-shipping-program.md) §7.3 (line 535), property and
fuzz actions print an opaque failure ID in CI, never a seed or input.

**In shadow**, the job runs the `BUILD` lines and then Kiln in the same job, so
the comparison does not depend on whether change detection selected lz77. They
must agree on: overall result, the set of test names with each pass or fail,
line coverage, and the digests of `dist/`.

## 9. lz77 climbs the VER ladder (P5)

### 9.1 Gaps against VER00 §3

VER00 (line 116): a rung is live for a language only when its lane exists and
passes conformance, and which rungs are live is policy read from a protected
ref. **This spec declares no rung live.** The pilot records "evidence ran and
passed"; a ship report still says `not-live` for any rung policy has not
switched on.

| Rung | lz77 today | Missing | Provided by | Pilot status |
|---|---|---|---|---|
| E0 audit | a CHANGELOG note on CWE-789 and hostile-header tests; no `required_capabilities.json` | manifest with no capabilities; analyzer run; one row for each class of registry v2 | [VER15](VER15-weakness-registry.md), [VER15a](VER15a-weakness-registry-v2-and-lane-matrices.md), `typescript/ca-capability-analyzer` | evidence run; many rows stay `open` |
| E1 unit | two `node --test` files, 80% line gate | 95% library target; rejection cases; cases derived from Warrant `example` blocks | [VER04g](VER04g-typescript-warrant-compiler.md) | run |
| E2 integration | none | tests through the built public export. lz77 has no host capability, so there is no real service to integrate with | `node --test` | run; whether this satisfies E2 is Q5 |
| E3 property | a seeded round-trip sample, no shrinking | properties with shrinking and replay; Warrant `claim` blocks | [VER05a](VER05a-typescript-pbt-engine.md), `typescript/pbt` | run |
| E4 fuzz | none | campaigns over `decompress` and `decode` | [VER06b](VER06b-typescript-fuzz-engine.md), `typescript/fuzz` | run, **with hand-placed coverage edges**, not source coverage (as [VER09a](VER09a-typescript-sat-solver.md) §6 records) |
| E5 proof | none | a proof for all inputs | needs a TypeScript front end to the Warrant IR. VER09a gives a SAT solver only | **`not-live`** |
| E5 bounds | none | output, step and memory budgets in code, then proofs | budgets: slice 3. Proofs: VER20, no TypeScript path | budgets tested; proof **`not-live`** |
| E6 native/UI | not applicable: no user interface | | | not applicable |
| Microbenchmarks | none | a benchmark with deterministic counts | [VER07f](VER07f-typescript-microbenchmarks.md), `typescript/microbenchmark`, `rank-statistics` | run; timings reported, never gating |

"Derived evidence" in the sense of
[VER04h](VER04h-warrant-derived-evidence.md), where nothing is hand-written, is
a Rust pipeline. For TypeScript the harness is written by hand, as in
`typescript/ct-compare`. The pilot adds `code/specs/lz77.warrant`; whether the
TypeScript compiler's subset can express token lists is unverified (Q6).

### 9.2 What is wrong with lz77 today

Observed on 2026-12-23 with Node 22.23.5:

| # | Observation | Cause (`src/lz77.ts`) | Class |
|---|---|---|---|
| F1 | `compress` with `maxMatch` above 255 returns bytes that decompress to **shorter data, silently** | `setUint8` / `setUint16` truncate (233-235) | CWE-704 |
| F2 | a crafted input of about 4 MiB makes `decompress` die with an uncaught `RangeError` | no output budget; output built as `number[]` (188) | CWE-400, CWE-409 |
| F3 | `decode` accepts fractional or `NaN` offsets and emits zeros; `nextChar` 300 becomes 44 | only `0` and too-large are tested (196); no range check | CWE-20, CWE-704 |
| F4 | a truncated stream returns partial data with no error | count clamped (257), short header returns empty (250) | CWE-20 |

F3 is reachable through the token API, not from bytes. F4 is today's
*intended* behaviour and is asserted by
`tests/hostile_headers.test.ts:44-60`, so changing it is an API change (Q7).
The README also still describes `vitest`.

### 9.3 Hardening (slice 3)

- A typed `Lz77Error` with a closed code (`truncated`, `bad-offset`,
  `bad-token`, `bad-parameter`, `output-budget`) and a fixed message per code.
  No message contains input bytes or values.
- `decompress(data, limits?)` and `decode(tokens, seed?, limits?)` with
  `maxOutputBytes` (default 64 MiB) covering seed plus output.
- Decoding is two passes: validate every token and sum `length + 1` against
  the budget, then allocate **one** `Uint8Array` of exactly that size.
- Every token field must be an integer in range. `windowSize` 1..65535,
  `maxMatch` 0..255, `minMatch` 1..255, all integers.
- A stream whose length is not exactly `4 + 4 × count` is rejected.
- The amended behaviour goes into [CMP00](CMP00-lz77.md) first. Its
  invariants (line 457) describe encoder output, not hostile input.

### 9.4 CWE matrix

Status words follow VER15a: **excluded** (cannot happen, mechanically
checked), **discharged** (every item of the registry's `required_evidence`
supplied), **open** (anything else). VER15a line 119: if one required item
cannot be supplied, the row can only be excluded or open. "Tested" below is
evidence, not discharge.

Each test names a **negative control**: the bug is planted in a copy of the
source and the named action must fail.

| Class | (a) By construction | (b) Proved | (c) Tested, and the planted bug | (d) Residual and why it is hard to exploit | Row |
|---|---|---|---|---|---|
| CWE-409 decompression bomb | each 4-byte token yields at most 256 bytes, so output is at most 64× input, *given `length` comes from one byte* | none | bomb vector over budget is refused before allocation; property: output ≤ budget. Plant: check the budget after allocating, or drop it | a caller may raise the budget; memory is still linear in it | open: no proof, no streaming decoder |
| CWE-400 resource exhaustion | decode loops are bounded by token count and the budget | none | counted copy steps ≤ tokens + output; encode comparisons ≤ `windowSize × n × minMatch`. Plant: rescan the window per output byte | the encode bound is an argument plus a counter test. At limits (`65535`, `255`) it is large: callers must not take `windowSize` from untrusted input | open: registry asks for a step-bound proof |
| CWE-835 infinite loop (not in registry v2) | every decode loop counts up to a validated integer | none | `offset < length` overlaps; `Infinity`, `NaN` lengths refused. Plant: remove the integer check on `length` | engine defects | lane threat, tested |
| CWE-125 out-of-bounds read | no native code, so no memory disclosure; assumes V8 and no FFI | none | a JavaScript read past the end is `undefined`, a logic bug: property "every offset used is in `1..produced`"; reference-model comparison. Plant: `>` to `>=` in the offset check | engine defects | excluded (memory) once the analyzer confirms no FFI; logic case tested |
| CWE-787 out-of-bounds write | as above | none | a JavaScript typed-array write past the end is **silently dropped**: the decoder asserts its final cursor equals the computed size. Plant: size one byte short | engine defects | as above |
| CWE-190 integer overflow | numbers do not wrap; the budget keeps every sum far below 2^53; no bitwise arithmetic on sizes | none | count `0xFFFFFFFF`; huge limits refused. Plant: compute size with `\| 0` | none known | open: registry asks for proof |
| CWE-704 / CWE-681 conversion | none today (F1, F3) | none | type and range matrix for every argument of every export; round-trip over all legal parameters. Plant: remove the `maxMatch` check | values with hostile `valueOf` passed by a JavaScript caller; covered by the matrix | open: proof not live |
| CWE-20 malformed input | none | none | rejection corpus per operation and position; truncation at every byte; fuzz. Plant: accept a short stream | semantic validity of well-formed data is the caller's | open until the corpus items of the registry map |
| CWE-843 type confusion | TypeScript types vanish at run time, so nothing | none | the same matrix with strings, objects, `null` | as above | open |
| CWE-502 deserialization | tokens are built from four integers; no class or code is chosen by data | none | malformed-input fuzz. Plant: copy an extra field from input | none known | open: decoder proof not live |
| CWE-674 recursion | the source has no recursion | analyzer rule | analyzer negative control: add a recursive call | the analyzer's call-graph limits | open until the analyzer rule is declared live |
| CWE-407 algorithmic complexity | not excluded: `encode` is a search | none | the CWE-400 comparison counter | caller-chosen `windowSize` | open |
| CWE-209 error leaks input | fixed message per error code | none | property: no message contains any input-derived substring. Plant: interpolate the offset | stack traces show file paths, not input | lane threat, tested |
| CWE-1321 prototype pollution | nothing parses objects or writes a computed key | none | analyzer rule. Plant: write `obj[key]` | holds in fact today | open: VER15a needs a live analyzer rule |
| CWE-208 timing | the library handles no secret by contract: no keys, no comparison against one | none | not tested | **compressed length and encode time depend on content.** Mixing a secret with attacker-chosen data in one `compress` call leaks it (the CRIME family). The README must say so | excluded `no_secret_inputs`, with that warning |
| CWE-94, 78, 22, 79, 89, 116, 117, 1333, 362, 367 | no eval, process, file, UI, database, log, regular-expression or thread use | capability audit | analyzer run; plant an `eval` and a `node:fs` import | the analyzer is static and bypassable | excluded where the analyzer rule is live, else open |
| CWE-415, 416, 476 | garbage-collected runtime, no FFI | none | analyzer | engine defects | excluded (`gc_runtimes`) once analyzed |
| CWE-326, 327, 330 | no cryptography or randomness in the library | none | analyzer | none | excluded |

The report lists all 29 classes of
[registry v2](data/weakness-registry-v2.json). `CWE-681`, `CWE-835` and
`CWE-209` are not registry classes; they are recorded as lane threats.

## 10. Slices

Every slice is one pull request with `BUILD` or Kiln, or both, testing lz77.
Negative controls are automated tests that copy the package to a temporary
directory, plant the fault and require a nonzero exit.

### Slice 1: the plugin core slice and the npm plugin

**Files:** `code/packages/go/kiln-plugin/` (new), `code/kiln/plugins/npm/`
(new), `code/programs/go/kiln/pilotcmd.go` and `internal/pilot/` (replay,
stage, run, trace, report), lz77 `CHANGELOG.d/`, `tsconfig.unit.json`. Each
new Go package gets `BUILD`, `README.md` and a changelog.

**Accept:** `kiln pilot run typescript/lz77 --no-skip` runs `install`, `build`,
`unit` on all three systems; replay vectors match the Python reducer; the core
string check of §3.1 passes; on Linux a traced run has no undeclared read.

**Negative controls:** a planted failing test, a type error, and coverage below
80% each give a nonzero exit; a test that reads `README.md` fails; an
unparseable test output fails; a second claiming pack fails.

The first task of this slice is to show the KILN04 tracer completes on Node. If
it does not, slices 1-5 still land and slice 6 does not (Q8).

### Slice 2: the shadow job

**Files:** `ci.yml`, the marker (`shadow`), `.github/CODEOWNERS`, the validator
of §7.2 in the Go build tool.

**Accept:** §8's comparison is equal on three systems.

**Negative controls:** zero packages planned fails; zero tests fails; a
comparison with one differing test result fails; removing the job, adding an
`if:` to it, or removing it from `needs` fails validation; a `skipped` job
result fails the gate script; a marker added in a pull request is run by that
pull request.

### Slice 3: harden lz77

**Files:** `CMP00-lz77.md` (amended first), `src/lz77.ts`, the tests,
`README.md`, `required_capabilities.json`, `CHANGELOG.md`.

**Accept:** §9.3 is implemented; coverage at least 95%; `BUILD` and Kiln both
run the new tests. Changed expectations in `hostile_headers.test.ts` are
listed one by one in the pull request, each replaced by a stricter assertion.

**Negative controls:** each planted bug in the CWE-400, 409, 704, 787 and 20
rows fails `unit`.

Depends on Q7.

### Slice 4: the evidence actions

**Files:** the property, fuzz, bounds, integration and benchmark files with
their tsconfigs; `code/specs/lz77.warrant`; `package.json` gains
**new dev dependencies** `file:../pbt` and `file:../fuzz`; `BUILD` gains the
matching install lines and commands; declaration shards; marker
`required_actions`; a weakness report under the package.

This gives lz77 in-repo *dev* dependencies. It keeps no runtime dependency and
no dependent.

**Accept:** each row of §3.5 is its own action; every §9.4 row has a status;
no rung is labelled above what ran.

**Negative controls:** every "Plant" in §9.4 fails the action named; a fuzz
campaign that runs zero iterations fails; removing a required action fails.

### Slice 5: the flip, in two pull requests

**5a, native.** Marker `native`; `BUILD` stays. `publish.yml`,
`npm_lockfiles.py` and the orphan validator learn the states.

**5b, retired.** Delete `lz77/BUILD`; marker `retired`.

**Accept:** Kiln runs every action, with no skipping, on three systems; the
Go build tool no longer discovers lz77 and its validators pass.

**Negative controls:** unmarked and BUILD-less fails; `retired` but still
having a `BUILD` fails; a marker for a missing package fails; removing the Kiln
job fails; a pull request that adds a marker without running it fails;
`shadow → retired` in one step fails; a release of a retired package is
refused.

### Slice 6: records, then skips

**Files:** `internal/pilot/record.go`, `check`, `record`, `revoke`
subcommands, lz77 run records. The record check lands and gates first;
skipping is enabled in a second pull request after it.

**Accept, the demonstrations.** On Linux, counted from the report:

| Change | Actions that run |
|---|---|
| nothing under lz77 or its inputs | **0**, not even `install` |
| `README.md` | **0** |
| `src/lz77.ts` | `build`, `unit` and every other action that reads `src` |
| `tests/lz77.test.ts` | `unit` only (plus `install`) |
| the property test file | `property` only (plus `install`) |
| `package-lock.json`, `tsconfig.json`, or the Node pin | all |

On macOS and Windows every row runs all actions.

**Negative controls:**

| Fault | Required result |
|---|---|
| empty log, or a corrupt record on base | everything runs |
| a corrupt or hand-edited record added by the pull request | fail |
| `src` changed, no new record | `KILN_RECORD_STALE` |
| a record edited or deleted | `KILN_RECORD_REWRITTEN` |
| a failing test added and recorded | `unit` runs and is red |
| the same pull request pushed again while red | still runs, still red |
| a revoked digest | runs |
| a test that reads `README.md` | `KILN_UNDECLARED_READ` or a failed read, never a pass |
| a test that reads an absolute repository path | `KILN_UNDECLARED_READ` |
| the diff touches an engine path | nothing is skipped |
| tracer unavailable | nothing is skipped, and the action is not reported verified |

## 11. Where existing specs disagree

None of these specs is edited here. Accepting KILN22 accepts the deviation for
this one package.

| # | Existing text | This spec |
|---|---|---|
| C1 | KILN17:534 and :689: no cross-run reuse of `exec` products; reuse is the owner's decision | Reuses **no product**. It skips a verdict, as the ledger pass skip does, but from a new record. lz77's `dist/` has no consumer; any consumer would force `build` to run |
| C2 | KILN00 §10.2 (757): only trusted runs write shared records | Records are written by pull-request authors, and checked against files |
| C3 | KILN00 §10.5: the daily run writes tombstones | A person merges a revocation (§6.5) |
| C4 | KILN04:152: only trusted forced full builds trace; pull requests only look up | Pull-request runs trace, to enforce declarations; they write no manifest |
| C5 | KILN04 §2-3: the weak key holds the runner image and toolchains | The record holds tool versions, not the image (§6.7) |
| C6 | KILN05:152-153: static tools only | A separate pilot profile admits dynamic Node (§4.1). KILN05's profile is unchanged |
| C7 | KILN07: closed to `go/bitset`, with `@recipe`; one shard schema of per-key chains | `@actions:` keys (VER37 A4) and a second, chainless record schema |
| C8 | KILN17 §7.3, §7.4, §8, §13: import analyzer in the build, generated registration, memo, contract phase first | None of these is built. The plugin declares no capabilities and a test restricts its imports; that is weaker than §7.3 |
| C9 | KILN17 §4.2 lists no `run` hook | Actions are `exec` steps run by the core |
| C10 | KILN18 §9.2 (974): slice S1 is `go/bitset` at H2; TypeScript comes much later | A TypeScript leaf goes first, at no more than H1. S1 is not replaced |
| C11 | KILN18 §9.1: a native package is still shadowed by the old tool, and a move back needs the old carrier | Followed: slice 5 is two pull requests. After 5b, moving back means restoring `BUILD` from git |
| C12 | VER37 §8.4 (draft): narrow keys only when actions are traced **and** isolated under KILN05 | Traced and staged, not KILN05-isolated |
| C13 | VER00 §3: E5 is required everywhere; no lane, no shipping | E5 is `not-live` for TypeScript, so lz77 does not meet the ship gate |
| C14 | VER00 §7.3: fuzzing uses `node:inspector` coverage | The existing engine takes hand-placed edges |

## 12. Not claimed

- No hermeticity: the runner image is trusted and unkeyed.
- No proof about lz77 for all inputs.
- No protection against a pull request that rewrites the workflow and its
  validators together. Review and CODEOWNERS are the defence.
- No time saving worth the machinery on lz77 alone. The point is to show the
  mechanism with its failure cases.

## 13. Not decided / open questions

| # | Question | Recommendation |
|---|---|---|
| Q1 | Is the three-part trust rule of §6.2 what the owner meant by the changelogs storing hashes? | Confirm it, including "the head must be recorded when it differs from base" |
| Q2 | A wrongly merged record allows skips until revoked. Is that window acceptable? | Accept for the pilot. Require branch protection without administrator bypass, and add a main-red reminder |
| Q3 | Run records accumulate in the repository | Accept for lz77. Specify pruning before a second package |
| Q4 | A runner image update does not invalidate records | Accept; the forced main and scheduled builds cover it |
| Q5 | Does a public-export test satisfy E2 for a package with no capabilities? | Say so in a VER00 amendment, or report E2 `not applicable`; until then, do not report it passed |
| Q6 | Can the TypeScript Warrant compiler express lz77's claims? | Try in slice 4. If not, write the properties by hand and report them as not Warrant-derived |
| Q7 | Should truncated or inconsistent streams be errors? It changes documented behaviour that current tests assert, and other language ports share CMP00 | Yes, amend CMP00. Check the ports for F1-F4 separately |
| Q8 | Does the KILN04 tracer complete on Node 22 (threads, JIT, libuv)? | Spike first. If not, ship without skipping rather than weaken the trace rule |
| Q9 | A change to `pbt`, `fuzz` or the analyzer makes lz77's records stale, so that author must re-record lz77 | Accept for one package; before scaling, key on published artifact digests (VER37 §8.3) |
| Q10 | Which rungs can be declared live, and where is that policy? | None until VER01's policy data exists |
| Q11 | Should `ci.yml` itself require code-owner review? | Yes for the gate script, if the review load is acceptable |
| Q12 | Open PR #22552 moves per-change macOS jobs to the daily build. Does `kiln-pilot` follow? | Keep all three per change until the flip is done, then follow the build matrix |
| Q13 | How are CWE-400, 409, 190 and 704 ever discharged without a TypeScript proof path? | They stay `open` with approved exemptions until VER14 provides a front end |
