# Kiln

The private native request assertion owner retains bounded caller intent and original product identity metadata. Since #21728 it is wired to one consumer: the private, default-off native request audit described at the end of this README, which seals the inputs and products and compares them after successful cleanup, before publication. Every command and public wrapper still leaves it off. It does not attest to execution and grants no cache, SDK, site or Warrant authority.

Kiln is a language-agnostic, content-addressed build system. The design is in
[KILN00](../../../specs/KILN00-kiln-build-system.md); this program is its Go
implementation, built up one spec at a time.

## What is here today

- The standalone [`action-key`](../../../packages/go/action-key/README.md)
  brick, composed through the `internal/key` compatibility facade - the
  canonical **action key** encoder of
  [KILN02](../../../specs/KILN02-key-encoding.md) (key schema 1). A key is
  `SHA-256(preimage)`, where the preimage is a length-framed, section-named,
  bytewise-sorted encoding of everything that could change a build result.
  The encoder validates strictly and refuses (never repairs) non-canonical
  input. Protocol computation lives in the reusable pure module; vector JSON
  conformance and native vector-file loading remain internal to Kiln.
- Golden vectors at
  [`code/specs/fixtures/kiln/key-vectors-v1.json`](../../../specs/fixtures/kiln/key-vectors-v1.json)
  that any implementation must reproduce.
- `internal/source` - the **`Source`** interface of KILN00 section 13 (which
  files are we building, what is their snapshot id, what changed). `Git`
  shells out to `git` (never via a shell, NUL-separated output); `Folder` walks
  a plain directory honouring a `.kilnignore`, never following symlinks, and
  derives its `Revision` from file contents. Both share one glob language
  (`*`, `?`, whole-segment `**`) and return key-ready paths.
- `internal/host` - the **`Host`** interface (identity, host fingerprint,
  trust, shard, work dir, reporting). `Trusted()` means "may write the
  SHARED ledger" (KILN00 section 10.2). `GitHub` implements it exactly: the
  ref must be `refs/heads/<default branch>`, where the default branch comes
  from the GitHub-generated event JSON (`GITHUB_EVENT_PATH`,
  `repository.default_branch`) and `KILN_DEFAULT_BRANCH` can only narrow it,
  AND the event must be `push`, `schedule` or `workflow_dispatch`; everything
  else, including any error, is untrusted. That answer is only meaningful in a
  job that has run no untrusted code. `Local` (a developer machine) is never
  trusted but `WritesLocalLedger()`; `Untrusted` is what `Detect` returns when
  any CI indicator (`CI`, `GITHUB_*`, `RUNNER_*`, ...) is present but the
  environment is not exactly GitHub Actions, so a CI run is never mistaken for
  a laptop. Reports strip control characters and defang `::` / `##[` so
  untrusted text cannot inject workflow commands.
- `internal/envscrub` - `ScrubSecrets`: drops credentials (tokens, keys,
  passwords, `ACTIONS_*`, `INPUT_*`, `GITHUB_ENV`/`PATH`/`OUTPUT`/...) from a
  child environment (section 9.6 item 3). Git is always run with it, with all
  `GIT_*` removed and repo-configured hooks/fsmonitor disabled.
- A tiny CLI.

Of the four section 13 interfaces, `Source`, `Host` and `Ledger` are built (the
ledger is below). `Tools` -- managed tool provisioning, M5 -- is not: today a
tool is pinned and probed, never fetched.

### `.kilnignore`

One glob per line, `#` comments and blank lines skipped, matched against the
whole repo-relative path (at most 64 KiB, 1000 patterns, 64 segments each; the
file is never followed through a symlink; no negation, no basename shortcut, no trailing `/`).
`*` stays inside a segment, `**` as a whole segment spans directories. A path
is ignored if it or any directory above it matches, so `build` ignores the
whole tree and `**/*.log` ignores logs at any depth. `.git` is always skipped.

It uses the Go standard library plus in-repo modules (wired with `replace`);
it never depends on third-party modules. The in-repo modules are the shared
grammar lexer and parser, which Kiln uses instead of hand-written scanners,
the pure action-key protocol brick
(KILN04 section 4.9), and [`diagnostics`](../../../packages/go/diagnostics/README.md),
the shared problem, catalog and recorder shape that packages moving off `fmt`
adopt (KILN20). Those modules may themselves depend only on the standard
library or other in-repo modules. A CI check (`TestNoThirdPartyDependencies`, in `deps_test.go`)
enforces it: `go list -deps` filtered to non-standard, non-repo paths must be
empty, every `require` names a repo module, and every `replace` target is a
relative path inside the repo.

Kiln's shipped code is moving off `fmt` (KILN18 §3.5.1, issue #21842): some
hosts, such as WebAssembly, may not offer it. New code returns errors as
values (a closed `Problem` enum and an `*Error` with an index), hands
diagnostics to an injected `Recorder`, and keeps every sentence in the
package's `messages.go` catalog, as `code/packages/go/source-control` does
(KILN19 §5). `TestFmtRatchet` (`fmt_ratchet_test.go`) counts, per directory,
the references to `fmt` (`fmt.Errorf`, `fmt.Sprintf`, ...) in non-test files,
including Go programs under `testdata`; it refuses dot imports of `fmt`,
any `//go:linkname` and any symlink in the tree. It fails if a count rises above `fmtBaseline`
(`fmt_ratchet_baseline_test.go`), and also if one falls below it, so a change
that removes uses lowers the baseline in the same commit. It sees direct uses
only: a wrapper exported by a file that already uses `fmt` is not counted,
a function value or type alias of an `fmt` name counts once, and `fmt` still reaches the binary through the standard library and in-repo
dependencies.

The trace parser reads a strace line with the grammar path
(`code/grammars/strace`, through `strace-lexer` and `strace-parser`): it is the
production default (D24 PR 6). The old hand-written scanner is kept only as an
oracle on probation, reachable through the cross-check and never as a production
reader; there is no switch back to it (it is the lenient reader, so that would be
a soundness downgrade; rollback is a revert). The package's tests run both on
every `Parse` and fail on any disagreement the spec's table does not allow, and
`KILN_TRACE_DIFF=1` does the same for real traces (the kiln-sandbox CI job sets
it; a mismatch panics with a bounded, sanitised window of lines). The sandbox
job (only: it sets `KILN_G1_GATE=1`; elsewhere the figures are logged, not
enforced) also applies gate G1 (KILN04 section 4.9) in two parts: an absolute
floor of 8 MB/s (best-of-7 grammar-path pass 1) on a real trace of 32 to 128 KB
and on a fixed synthetic 64 KB slice (`synthetic-slice`), and, on that slice
only, a host-normalised floor of 14 MB/s (the rate is rescaled by a frozen,
parser-shaped reference kernel timed beside it, nominal rate 72 MB/s calibrated
over 8 CI legs, so a slower runner is not read as a slower reader). Larger
traces are logged for the census only. The old scanner is deleted in PR 8, after
a soak.

## Usage

```
go build -o kiln .
./kiln version                                   # kiln 0.1.0 (key schema 1)
./kiln verify-vectors ../../../specs/fixtures/kiln/key-vectors-v1.json
./kiln plan --root /path/to/repository --package code/packages/go/example
```

`kiln plan` accepts one `kiln 1` one-off BUILD file and emits an
`unresolved-structural` JSON plan. It uses the shared grammar lexer/parser,
matches source files through `Source`, and never resolves or executes tools.
The initial profile supports `inputs`, `test-inputs`, `tools`, `outputs`,
`build`, `test`, and the `copy`, `mkdir`, `remove`, and `write` built-ins.
Rules, overlays, interpolation, fetch, shell blocks, and action keys are not
part of this bootstrap profile. See
[`KILN05`](../../../specs/KILN05-native-bootstrap.md) for its exact limits.

`kiln build --check` runs one admitted target on Linux/amd64. Pin every
declared tool by lowercase SHA-256 and absolute executable path:

```
./kiln build --check --root /path/to/repository --package code/packages/go/example \
  --tool "compiler=${COMPILER_SHA256}@${COMPILER_PATH}"
```

Set `COMPILER_SHA256` to the tool's lowercase SHA-256 and `COMPILER_PATH` to
its absolute executable path; repeat `--tool` for every declared tool.
The command stages the static runner and tools privately, executes build and
the required nonempty test phase in separate disposable workspaces, and emits
a compact receipt only after successful testing and cleanup. It is uncached
and does not copy outputs into the checkout. The accepted execution and
receipt contract is in [`KILN05`](../../../specs/KILN05-native-bootstrap.md).

Opt into verified byte delivery with `--export-dir /absolute/path/to/empty-dir`.
Create that real empty directory first, outside source and execution roots.
After testing and cleanup, the selected native adapter writes fixed ordinal
files such as `000000.blob`, indexed by the unchanged receipt's sorted outputs.
Logical output names never become host paths. This is transport, not a cache;
partial files without exit zero and a complete valid receipt are not results.
The [declared-package adapter](ci/DECLARED_PACKAGE.md) reads those bytes into
the standalone CAS through portable injected interfaces and finalizes a
verified product record. See [`KILN08`](../../../specs/KILN08-verified-output-cas.md).

`--receipt-version 2` selects the bounded
[`KILN11`](../../../specs/KILN11-native-snapshot-receipts.md) fixture audit
profile. Default and explicit version `1` retain their exact existing bytes.
V2 associates a success receipt with held BUILD/source identities, staged
runner/tool identities, actual initial file modes, ordered effective argv,
cwd/configuration identities and original products transferred into testing.
Raw source, argv, environment, configuration and absolute paths are not
printed. The native application observes its owned bytes/handles; the internal
portable `nativecapture` component validates and encodes bounded values.

This opt-in profile allows at most 192 KiB of canonical snapshot metadata,
256 KiB for the complete receipt and 16 MiB aggregate canonical plan/argv
preimages. It counts before whole encoding and before native child entry;
larger v1 inputs can refuse v2. Unsupported/repeated versions and missing or
inconsistent capture facts refuse without a v1/output-adapter fallback.
The current Python declared-package application continues requesting v1;
adopting v2/products in that application requires a separate consumer contract.

The snapshot SHA-256 is an audit byte identity, not an action key or proof of
truth, authenticated execution, determinism, complete reads, reusable outputs
or cache eligibility. Exact config/cwd identities bind random private paths
for this run, with no path normalization. Initial modes are observed through
creation descriptors because requested `0600` permissions can be reduced by
umask. Later step mutations are not continuous snapshot observation. The
strict hosted static-tool fixture is independently required as the exact
`TestSandboxNativeBuildCheck/captured-static-tool` subtest; absence/skip fails
the existing JSON gate. Local builtin execution or tool preparation alone
does not qualify that hosted execution requirement.

The internal pure `nativeaction.MapNativeAction(prepared, products, phase)`
can map a completed native capture to a KILN02 semantics-version-3 build or
test audit key. Its current scope is deliberately builtin-only: any declared
tool, tool step, action identity or configuration refuses. This restriction
does not prove that ambient tools or host state are closed. It does not add a
CLI caller, receipt field, or cache lookup, restore or skip authority. The
mapping contract and known-answer vector are in
[`KILN13`](../../../specs/KILN13-native-action-mapping.md).

The recipe binds run-specific cwd and effective-argv identities byte-exactly;
there is no path normalization or path-independent key claim. Source and test
product inputs bind original bytes, and test products use the retained original
product identity rather than a writable test copy. These semantics-3 keys are
audit mappings only: they do not qualify all hosts, tools, or workloads for
cache reuse or authenticate producer observations.

The hosted sandbox job retains its complete Go test JSON stream for seven
days as `kiln-native-capture-<OS>-<run>-<attempt>`, even on failure; a missing
stream fails evidence retention. Review that stream for the exact subtest's
passing outcome, absence of skips and `KILN11_CAPTURE_VERIFIED` marker. The
marker reports the fixture's independent checks using facts held in memory;
the archive does not supply complete raw config/cwd/argv preimages for external
identity reconstruction. Events can include fixture diagnostics on failure;
retention adds no separate raw-strace, configuration, source or product files.

The separate [compiler contract experiment](ci/COMPILER_CONTRACT.md) examines
one fixed Go provider/consumer pair. It compares complete compiler-facing
archives and consumer context, conditionally avoids a second consumer compile,
and always relinks and executes the changed implementation. Inline, generic,
constant and layout edits plus a stale-link fingerprint refusal are mandatory
controls. This trusted-host fixture is not a production cutoff, cache,
sandbox or Warrant guarantee.

The pure [change-checkpoint helper](ci/DECLARED_PACKAGE.md#describe-a-supplied-checkpoint)
associates every caller-supplied immutable shard with exact existing snapshot
bytes under [KILN12](../../../specs/KILN12-change-checkpoint-descriptor.md).
It performs full replay and accepts explicit output-byte budgets. Its generated
descriptor is provenance for the supplied history; it adds no CLI writer,
CAS transfer, replay shortcut, cache reuse or history deletion.

Native checkout/control and caller-tool reads first pin each leaf without
opening its device driver, require a regular inode and expected snapshot, then
read only that exact held inode. Parent admission requires trusted kernel
current-process procfs for owned-descriptor reopening; it never follows a caller
procfs/link path or adds a sandbox-visible host root. Only an initial missing
`.kilnignore` lookup uses default ignores; later admission failures refuse.
The native build command checks its actual runtime host before parsing flags or
accessing inputs. Android/amd64 is refused with the existing `SANDBOX` status,
while N1 planning remains available. This adds no Android or SDK support.

```go
k, err := key.Key(action)   // [32]byte
fmt.Println(key.Hex(k))     // 64 lowercase hex characters
```

## The leaf-package pilot (`kiln pilot`, KILN22)

```text
kiln pilot run typescript/lz77 --no-skip [--root DIR] [--report FILE]
```

Runs the actions the package's `CHANGELOG.d/` declares. Each action gets a fresh
tree holding only its declared inputs and the outputs of the actions it uses;
every file is hashed before and after, and the pack's `Judge` gives the verdict.
Exit 0 means every action passed, 1 that something did not, 2 a usage error.
There is no skipping: the flag is required.

A test action is judged on Node's line, branch and function counts and, beside
them, on the share of each source's code that ran, taken from V8's raw ranges
through the compiler's maps (KILN22 section 4.5; the rules are in
[the npm pack](../../../kiln/plugins/npm/README.md)). The report prints it as
`range`. For that the core gives the last step of an action its extra
environment, reads the files the pack names before that step runs, and reads
the raw coverage directory afterwards (256 files and 64 MiB at most).

### Kiln accounts for every file

Kiln's inputs and outputs are listed by path (KILN22 sections 3.4 and 3.6).
Each tracked file of the package has an `@file:<path>` record with a role
(`source`, `test`, `config` or `doc`); only the log's own files are exempt. A
`null` value is a tombstone: the same pull request deletes the file, and adding
it back needs a change that names the tombstone. Action inputs and outputs are
exact paths; the one pattern is the fetch's dependency directory.

Before anything runs, the tracked files are compared with the records:
`undeclared-file`, `declared-file-missing`, `tombstoned-file-present`. The pack
holds each compiler configuration's `files` to the declared sources
(`compile-list-mismatch`). A declared output that is not written, or a written
file that is not listed, fails the action, and so does a file the judge read
that differs from the bytes that were staged (`judged-bytes-differ`).

### What the host does, and does not yet

- A command gets nothing of the host's environment, except five variables on
  Windows without which programs do not start, and the proxy for the fetch.
- Each command runs in its own process group, which is killed when it ends.
  Gaps: a process that starts its own session leaves the group, and Windows has
  no Job Object yet.
- Network isolation is **not** enforced in this slice; the report says so.
- Reading back a tree is bounded (16 MiB a file read, 256 MiB a file hashed,
  2 GiB and 200000 entries a tree).
- The report is removed at the start and renamed into place at the end. It
  records whether the files came from git or from a plain folder, which is used
  only when there is no `.git` at all.

### The pilot gate (`kiln pilot validate`, `kiln pilot gate`)

```text
kiln pilot gate --head DIR --base DIR --base-commit SHA \
    [--bootstrap] [--summary FILE] [--report FILE]
```

This is the gate script of the `kiln-pilot` job (KILN22 section 9.1). The job
checks out the commit under test in `head/` and its first parent in `base/`,
**builds Kiln from `base/`**, and runs that program on both. A change to Kiln,
to the plugin or to the test library therefore does not judge itself.

1. The program checks the commit stamped into it: it must be `--base-commit`,
   which must be the first parent of head's commit and the commit of `base/`.
2. `validate` applies the marker rules of section 8.2: the union of both
   trees' `code/kiln/owners/`, one state step per change, the job wired into
   "CI gate" with no `if:`, no test file left unrun, no test name dropped
   without `removed_tests`.
3. Each marked package's actions run, with `test-bootstrap`, `pbt`, `fuzz` and
   the base compiler settings served from `base/`. A change that spells one of
   those paths differently, stages anything else from outside the package, or
   takes a test tool from somewhere else is refused. Head's tests run here,
   unsandboxed.
4. Only then do the `BUILD` lines run, and their result is compared: overall,
   test names, line and branch coverage, compiled files. A difference is a
   finding, listed in the job summary, and blocks a move past `shadow`. The
   summary file is replaced after those lines have run.

`code/kiln/owners/<language>/<name>.json` marks a package:

```json
{"schema":"kiln-owner/1","package":"typescript/lz77","state":"native",
 "required_actions":["install","install:test-bootstrap","dep:test-bootstrap","build",
  "install:pbt","dep:pbt","install:fuzz","dep:fuzz","property","fuzz","bounds","unit"],
 "removed_actions":[]}
```

The states are `shadow` (the build tool decides, Kiln also runs), `native`
(Kiln decides, `BUILD` still runs beside it) and `retired` (no `BUILD`, Kiln
only). A change moves one step.

### Retiring: `kiln pilot history`

A move to `retired` needs 20 clean comparisons in a row on each of Linux,
Windows and macOS, spanning at least 7 days, the newest at most 72 hours old
(KILN22 section 8.1). `kiln pilot history --head DIR --base DIR --base-commit
SHA --repository OWNER/NAME` decides it from the gate reports of past `push`
and `schedule` runs of `ci.yml` on `main`, read through GitHub's API by the `gh` program with the
token in `KILN_HISTORY_TOKEN`. It runs as the `kiln-pilot-history` job (job id
`kiln-history`, `actions: read`, calling `.github/workflows/kiln-history.yml`),
which "CI gate" requires. Clean runs count only if their commit is the base
commit or an ancestor of it. Anything that
cannot be read is "not proven".

`validate` and `gate` cannot read the history, so they accept the move only
when head's `ci.yml` wires that job exactly (else `retire-unproven`), and
refuse it in a change that also edits `.github/`
(`retire-with-workflow-change`).

A marker may also list `retired_tests`: declared test names that need no block
in the package's Warrant contract, for removing a block in two changes (KILN22
section 5.1).

A marker may also raise the evidence floors of the `property` and `fuzz`
actions: `"evidence_floors": {"cases": 2000}` (also `iterations`, `accepted`).
`kiln pilot validate` refuses a change that lowers or drops a floor base has
(`evidence-floor-lowered`), or that takes an error code out of a package's
Warrant contract (`contract-error-removed`). It also refuses removing the
`property` or `fuzz` action, a property test or a fuzz target
(`evidence-removed`), moving a property test or fuzz target to another action
by name (also `evidence-removed`, whatever the counts), the marker of a package with either action
(`evidence-marker-removed`), a marker
with floors (`evidence-floor-lowered`), or the contract from `unit` or
`property` (`contract-undeclared`) (KILN22 slice 4b).

| piece | job |
|---|---|
| `internal/pilotgate` | the gate's core: markers, validation (with the package's Warrant contract held to base and head), comparison, summary. No host access |
| `pilotgatecmd.go` | its only wiring: both checkouts, git, temporary trees, processes |
| `internal/pilot` | the core: replay, plan, stage, run, judge. No host access; a test enforces the imports |
| `internal/pilothost` | temporary trees and processes (hand-written bridge; to be generated from Warrant capability contracts) |
| `pilotcmd.go` | the only wiring |
| `pilotpacks.go` | the only core file that imports a language pack |
| `code/packages/go/kiln-plugin` | the pack interface |

The tests need the pinned Node toolchain and reach the package registry. That
is Node 22.23.5 with npm 11.13.0, not the npm that release bundles; with mise's
Node, run `npm install --global npm@11.13.0` once. On Windows the copy beside
`node.exe` is the one used, so add `--prefix` with Node's directory.

Not done yet: tracing on Linux, records and skipping, the sabotage run, and the
guard defined on the base branch (section 5.5), without which the workflow that
calls the base-built judge is still read from the change. Code under test runs with this process's
authority.

## Regenerating the vectors

The vectors are defined in `internal/key/vectors_def_test.go`:

```
go test ./internal/key -run TestGenerateVectors -update
```

Changing a vector's expected value is a key-schema change; bump the version
in KILN02 first.

## Testing

```
go vet ./... && go test ./... -cover -count=1
```

All three BUILD fronts run the complete test suite with `-count=1`, so fixture
changes outside the Go module cannot be hidden by a cached test result. Go's
compilation cache remains enabled, and coverage is still collected.

Source paths are stricter than KILN02 keys: a backslash, a colon or a Windows
reserved device name (`CON`, `NUL`, `COM1`, ...) in any path is refused on
every platform so listings, and therefore keys, agree across operating systems.

## Ledger

`internal/ledger` is the directory ledger of KILN00 section 10: a directory of
immutable JSON-lines segment files (`<10-digit sequence>-<16 hex>.jsonl`) that
record which action keys passed (`pass`) or were revoked (`tombstone`).
Hashes and provenance only; no build output.

- `Open(dir, ledger.Shared|ledger.Local).Lookup(keys)` returns each key's newest record if it is a pass.
  Newest means: later `at`, then higher segment sequence, then higher segment
  name, then later line; at equal `at` a tombstone beats a pass. A newer tombstone hides a pass; a newer pass un-shadows
  the key. Any unreadable or invalid segment fails the whole lookup (a skipped
  segment could hide a tombstone and resurrect a false hit).
- `Store.Record(records, auth, now)` writes one new segment atomically (temp
  file in the same directory, fsync, rename, directory fsync). `auth` is an
  `Authority` (`Trusted()`, `WritesLocalLedger()`, implemented by the Host): a
  shared ledger needs `Trusted()`, a local one `WritesLocalLedger()`, and nil or
  anything else yields `ErrUntrusted`. Records dated more than `MaxClockSkew`
  (1 minute, `MaxRecordSkew`) after `now` are refused.
- `ledger.Merge(snapshotDir, deltaFile, outDir, auth, now, prune)` is the core
  of the `ledger-merge` job: it needs `auth.Trusted()`, strictly validates the
  delta (one bad record rejects it all), restamps the delta (a pass keeps its
  earlier `at`, capped at `now`, so a stale pass cannot undo a newer tombstone;
  a tombstone is stamped `now`; `now` is a parameter, so output stays
  deterministic), refuses snapshot records dated
  after `now` plus the skew, unions with the snapshot, keeps one record per key,
  and writes deterministic sorted output to a `<outDir>.partial-*` sibling that
  is renamed into place (removed on error). Merge assumes the delta came from a
  run the Host marked trusted; a compromised trusted job can still forge passes,
  which re-stamping, the daily uncached run and tombstones bound. `OlderThan(cutoff)` prunes, but never drops a tombstone
  while a pass for its key survives.
- Decoding is strict and canonical: lowercase 64-hex key, known kind, UTF-8
  without control characters, target at most 512 bytes and other fields at most
  128, UTC whole-second `at`, no unknown fields, one JSON value per line that
  must equal the canonical encoding. Caps: 50,000 records and 16 MiB per
  segment, 10,000 segments and 1,000,000 records per directory, all enforced
  while reading.
- Segment names are pattern-checked before any path is built; symlinks and
  non-regular files are refused (regular-file check on the open descriptor).

## Manifest store (`internal/ledger`, KILN04 stage 2)

Manifests are a store-only record kind in a `manifests/` subdirectory of the
ledger directory: for one weak key, the sorted names (`pkg:`, `path:`,
`list:`) a traced build read. They hold names only, never digests, and can
never cause a hit by themselves (the strong key still needs a pass record).
The pass-ledger reader never opens that subdirectory, and a manifest line
dropped among pass segments is refused (and the reverse).

- `OpenManifests(ledgerDir, scope).Record(manifests, auth, now)` writes one
  immutable segment through the same `Authority` gate as passes. Manifests
  are not restamped. A record over 8,192 entries, 512 bytes per name or 1 MiB
  per line is refused with `ErrManifestTooLarge` (`manifest-too-large`).
- `.Load(now, wanted)` returns a `ManifestSet`; `wanted` is an optional set of
  weak keys (`nil` keeps everything; a non-nil set ignores every other record
  while parsing, so memory follows the caller's packages, not the store), and
  `Retained(weak)` is `Manifests` with each verified id, computed once at load.
  `Manifests(weak)` gives at most 4
  manifests, newest first by `(run, at)`, with distinct ids (the id is the
  SHA-256 of the entries list, verified on read). Records older than 30 days
  are dropped, and a re-recorded id does not crowd out other read-sets.
- Reader policy: an over-cap record or segment is dropped and reported in the
  `ManifestReport`; structural corruption (non-canonical line, unknown field,
  id mismatch, bad entry, a store over 256 MiB) makes the whole store
  unusable and `Load` returns an error, so there are no hits.
- `MergeManifests(snapshotDir, deltaFile, outDir, auth, now)` is the manifest
  half of `ledger-merge`: it needs `Trusted()`, reads the delta strictly,
  applies retention, and writes a deterministic new snapshot.

## Legacy keys (`legacy-plan`)

`internal/legacy` implements the core of [KILN03](../../../specs/KILN03-legacy-keys.md):
keys for today's shell BUILD files, in **shadow mode** (nothing is skipped).

```
kiln legacy-plan --graph <graph.json> --out <plan.json> [--os linux|darwin|windows] [--root <dir>] [--source git|folder] [--probe]
kiln explain --plan <plan.json> <package>
```

- The graph is the `kiln-legacy-graph/1` export of the old build tool. It is
  loaded strictly (schema, unknown fields, size cap, sorted and unique lists,
  every edge names a listed package, every path valid per KILN02).
- Per package: the **closure** (the package, its `dev_deps`, and everything
  reachable through `deps[OS]`, nested packages and enclosing packages, for
  every member), each member's **own digest** (every file under its directory
  except nested packages'), and its **reads** (`repo_inputs`, globs, the
  repository-source-input boundary file, and configuration files sitting in
  ancestor directories). Directory and glob reads become one `consumed` entry
  holding a tree digest that covers paths, kinds, executable bits and content.
  `tool:build-tool` digests the old build tool's source, its in-repo `replace`
  targets, `go.work` and `vendor/`.
- The key is a KILN02 key with **semantics version 0**. Every package carries
  `m1-incomplete:trace` (no traced read-set exists yet, KILN04), so none is
  `cacheable` yet. Packages whose closure has an unpinned language
  (`code/kiln/legacy/pinned.json`) are class `unpinned`;
  `unknown-repo-inputs:<name>`, `unknown-toolchain:<name>`, `never.json`
  entries and a missing BUILD file for the OS are `uncacheable`.
- **Tools** (KILN03 section 4). `code/kiln/legacy/toolchains.json` maps each
  closure language and extra toolchain to `pins` (an exact version from the
  repository's committed pins, or `image`, meaning the runner image supplies it
  and `Host.ImageID()` is the identity), `probes` and `roots` (the directories
  of each tool, for `ConstructPATH`). The `tools` section of the key holds the
  pins of every language in the package's closure plus the always-included set
  (`sh`/`bash`, `cc`, `ld`, `strace` on Linux, `xcode-select` on macOS) as KILN02
  kind-2 entries; `policy:toolchains.json` is a consumed entry. A closure
  language or extra toolchain with no entry is the hard reason
  `unknown-toolchain:<name>`, never "no tools". `ToolsFor` and `ConstructPATH`
  are plain functions for the KILN04 weak key.
- **Probes** (`--probe`, off by default, only for the platform the machine
  runs). Each probe runs with no shell, an environment of just a fixed `PATH`
  (toolchain directories only), `LANG=C`, `TZ=UTC` and a private `HOME` and
  working directory, a 10 s timeout and 64 KiB of output; a binary that resolves
  inside the checkout is refused. Output must carry the pin as a whole token, or
  the package gets the soft reason `probe-mismatch:<tool>` (reported, never a
  class). An absent tool is not an error. The plan's `probes` array shows each
  tool's status.
- **Environment** (KILN03 section 5). `code/kiln/legacy/env.json` is a strict
  allowlist (a trailing `*` makes a prefix). Each set, matching variable goes
  into the `env` section with its value; an unset one is omitted. A name
  containing `:` is reserved, and a name that is secret-like after expansion is
  an error that names the variable. `policy:env.json` is a consumed entry. Plans
  and `kiln explain` show tool names (`name@pin`), env variable names and the
  tools and env component **digests**, never values.
- `code/kiln/legacy/host-roots.json` (KILN04 section 5.3: `roots`, `ephemeral`,
  `absent-ok`) has a strict loader that cross-checks tool names against
  `toolchains.json`. Only its digest is for the KILN04 weak key; nothing in the
  static key reads it yet.
- **Advisory hints** (KILN03 section 6) come from static scans of each
  package's own files, its closure members' files and its reads, in the same
  pass that hashes them: a `../` path that leaves the package, closure and
  reads is `escape:<path>`; indirection markers (`dirname`, `$PWD`,
  `git rev-parse`, a bare `cd ..`, an absolute path, ...) are `indirect:<file>`;
  text over 256 KiB or an executable that is not text is `unscanned:<file>`.
  They land in each record's sorted, de-duplicated `hints` array (at most 16
  per kind), are counted in `histogram.hints`, and make **no soundness or
  security claim**: they are for triage and debugging, and can neither make a
  package cacheable nor uncacheable. `kiln explain` prints them in a separate
  section labelled advisory. Soundness for reuse will come from traced
  read-sets recorded under `strace` on trusted CI (KILN04, forthcoming), so
  every package also carries `m1-incomplete:trace` and none is `cacheable`.
- **Symlink rules stay hard.** A symlink (in the package, a closure member or a
  read) that does not resolve, through any chain or directory link, to the
  package, closure or reads, that leaves the repository, or that exhausts the
  40-hop limit, is the reason `symlink:<link>`; a symlinked BUILD file is
  `symlink:<build-file>` and has no key. These make the package `uncacheable`.
- The Git source refuses to plan when any untracked, non-ignored file exists
  (build products would enter the digests). `--source folder` has no such
  check: it prints a warning to stderr and keeps going (shadow mode), so run it
  only on a tree that is known to be clean. Output is deterministic JSON,
  written atomically, ending with a histogram of classes, reasons and closure
  sizes.
- Glob semantics are pinned by
  [`glob-cases-v1.json`](../../../specs/fixtures/kiln/glob-cases-v1.json), which
  the old build tool's matcher must also satisfy.

## Trace parser (`internal/trace`, KILN04 stage 1a)

`internal/trace` is the pure parser for traced read-sets: it turns the text
written by `strace -f --quiet=attach -y -s 4096 -o <file>` into an ordered list
of path events plus the process tree. It never runs `strace` and never touches
the filesystem.

```go
tr, err := trace.Parse(file, "/work/repo", trace.Limits{})
// tr.Events: Pid, Syscall, Kind, Path, Path2, DirfdPath, ReturnFDPath, Result, Flags, Addr
// tr.Procs / tr.Exits: the process tree and exit statuses
```

- **Closed table.** Every syscall name is handled (open, metadata, listing,
  directory, write, process, network), ignored (no path), or refused. An
  unknown name is `trace-incomplete:unknown-syscall:<name>`, a refused one
  `trace-incomplete:refused:<name>`; `clone` with `CLONE_UNTRACED` or any
  `CLONE_NEW*` is `trace-incomplete:clone-flags`.
- **A real scanner, no regular expressions.** `<unfinished ...>` and
  `<... X resumed>` halves are paired per pid; strings are unescaped exactly
  (`\"`, `\\`, `\n`, octal, hex); `-y` annotations such as `3</a b/c>` are read
  with their `\<` and `\>` escapes. Truncated (`"..."...`), non-UTF-8,
  `(deleted)` and ambiguous paths are errors.
- **Process model.** Each process has a working directory (copied by
  fork/clone, shared under `CLONE_FS`, changed by `chdir`/`fchdir`). Every pid
  must have an exit line and every split call must be resumed.
- **Fail closed.** Every refusal is a `*trace.Error` whose message is
  `trace-incomplete:<detail>`, with a stable detail and no path text. Line,
  total-byte and record caps (defaults 1 MiB, 64 MiB, 1M records, a
  resident-memory bound) give `trace-incomplete:size`; argument counts are
  bounded while scanning (`arity`).
- **Working directory.** A child's cwd is snapshotted when the parent's
  `fork`/`clone` succeeds; a split call uses the cwd at its start; a `chdir`
  or `fchdir` on a cwd shared with another process (`CLONE_FS`, threads) is
  `cwd-race` only when a sharer's cwd-dependent call overlaps its interval
  (D46). A trace whose
  last line lacks its newline is incomplete.
- **Sandbox helper.** `trace.ParseOptions(r, cwd, trace.Options{HelperRoot: true, HelperExe: kiln})`
  models the helper tree: the root (and its threads) spawns exactly one init
  child, which sets up, may re-exec `HelperExe`, and then execs the step; the
  first successful exec of a non-Kiln path is the step. Root events and the
  init child's setup are discarded (failed execs of other paths are kept);
  `unshare`, `mount`, `pivot_root` and the like are tolerated there only. The
  step's cwd must equal `cwd`. After the spawn the root may only wait, or
  create a runtime thread (a successful `clone`, not `clone3`, with `CLONE_VM`,
  `CLONE_SIGHAND`, `CLONE_THREAD` and nothing the Go runtime does not use,
  D51). `Trace.StepExit` and `Trace.InitPid` give the
  init child's status and pid. Violations are `helper-spawn`,
  `helper-activity`, `helper-exe`, `helper-no-init`, `helper-no-exec`,
  `helper-cwd` and `helper-config` (KILN04 section 4.5).
- **Boundary.** Paths are reported as printed, with the working directory or
  `dirfd` path they are relative to. Resolving them against a tree (symlinks,
  `..`, stability) is stage 1b.

Fixtures in `internal/trace/testdata/` are hand-written in strace 6.x format;
`FuzzParse` checks the parser never panics and only ever returns
`trace-incomplete` errors.

## Trace classification (`internal/traced`, KILN04 stage 1b-i)

`internal/traced` turns the parsed traces of one action into a **raw record**:
what the action observed, what it wrote, and every reason its trace cannot be
trusted. It is pure; everything outside the traces is injected.

```go
cfg := traced.Config{
    Root:      "/work/repo",                     // the real checkout path
    Packages:  traced.NewPackageIndex(relPaths), // nested-aware
    Tree:      tree,                             // tracked tree (SourceTree adapts a Source)
    FS:        disk,                             // post-run Lstat, Readlink, ReadHead
    HostRoots: hostRoots, Pinned: pinned, Tools: weakKeyTools,
    Home: home, Tmpdir: tmp, JobStart: start,
}
rec, err := traced.Classify(cfg, traced.Input{
    Package: "code/packages/go/parser",
    Traces:  stepTraces,   // one per BUILD step, in order
    Recipe:  recipeLines,  // required: the expected `sh -c` lines
})
// rec.Entries: ["list:code/packages/go", "path:go.work", "pkg:code/packages/go/lexer", ...]
// rec.Reasons: ["host-read:$HOME/.cache/x", "network:/usr/bin/curl", ...]
```

- **Entries** are `pkg:<package>` for a path inside a package (tracked or not,
  the deepest package wins), `path:<rel>` outside every package (an absent path
  at its first absent component) and `list:<rel>` for a listed directory. A
  path the action made itself, or that lies under a directory it made, is its
  own output and records nothing.
- **Resolution** walks each path through the post-run disk, expanding symlinks
  (40 hops) and applying `..` to the resolved directory. Every crossed link is
  an observation. A component that may have changed under the action is
  `trace-incomplete:unstable-path`, with three narrow exceptions (KILN04 5.5):
  a successful open settles its own final name, a stat or exec of a name whose
  whole change log is `O_CREAT` opens (and at most one later `unlink`) is
  accepted, and `$HOME` itself may be stat'ed when the checkout is under it.
- **Exec** reads the program, its `#!` chain and the ELF loader. `/proc` and
  `/dev/fd` follow the ephemeral list. Reads outside the repository follow
  `host-roots.json`. Network use is judged by address.
- **Writes** are coarsened to write roots; tracked paths written are listed
  separately and give `writes-tracked`. Untracked observations and traversed
  components are exposed for the merge job's cross-action checks (KILN04
  section 7). There are no digests in a raw record.
- **`rec.WritesComplete`** (KILN04 5.5, W1 to W10) says `Writes` and
  `TrackedWrites` list every in-repository path the action wrote. It fails
  closed: false when a write could not be placed (including a `..` past a
  missing component, a `/proc` name, `.git`, the root), when a write went
  through a component the stability rule rejected, on a list or budget cap, and
  on a truncated, killed or recipe-mismatched trace. A read-only reason does not
  clear it. It is not in the record's JSON: the recorder copies it with
  `recfmt.CompleteOf` to the shard record's `writes_complete`, which the merge
  honours only when `HonourWritesComplete` is on (off by default).
  `RecorderVersion` became 2 when this field was added (see `internal/legacy/traced.go` for the current value).
- `CheckRecipe(steps, lines)` compares each step's exec argv with the expected
  `sh -c` lines. Fewer traces than lines are accepted only as a byte-exact prefix
  whose last step exited non-zero (a failed action, KILN04 D36).

The decisions are in KILN04 section 5.5. `FuzzClassify` checks the classifier
never panics and always returns sorted, unique, clean output.

## Traced keys (`internal/key/traced.go`, `internal/legacy/traced.go`, KILN04 stage 1b-ii)

A traced action has two KILN02 keys of semantics version 2. The **weak key**
covers what a trace cannot see (platform, image, BUILD recipe, the
`tool:build-tool` and `policy:` digests, the static closure's tool pins, and the
scrubbed environment). The **strong key** is the weak key with `consumed`
replaced by `weak:` -> W plus one entry per manifest entry, each paired with its
digest as it is now.

```go
tr, err := legacy.NewTraced(graph, opts, "/abs/checkout", []string{"-exec-wrapper=/k"})
w, err := tr.WeakKey("code/packages/go/example") // *legacy.Refusal if not traceable
env := w.Environ()                               // exactly what the recorder runs with
s, err := tr.StrongKey(w, []string{"pkg:code/packages/go/dep", "path:code/x.py", "list:code/shared"})
```

- **Digests** (`internal/key`): `path:` states `00` absent, `01` directory,
  `02||exec||SHA-256(content)` file, `03||bytes(target)` link; the missing-package
  digest; the sorted listing digest; and `T(q)`, which adds the names of directly
  nested packages to `D(q)`.
- **Digest provider** (`Traced.CurrentDigests`): memoised, reads only the tracked
  tree through `Source`, never the disk.
- **`ScrubbedEnv`**: allowlist, then `HOME`/`TMPDIR`, then a constructed `PATH`,
  then `LANG=C.UTF-8` and `TZ=UTC`, later steps winning. One source of truth for
  the key and the recorder.
- Only strong keys hold `weak:`, so the two can never collide. An entry that is
  not `pkg:`, `path:` or `list:` is refused.
- Golden vectors for all of this are in `key-vectors-v1.json`; `kiln
  verify-vectors` checks them.

## Sandbox (`kiln sandbox-exec`, `internal/sandbox`, KILN04 stage 3b)

`kiln sandbox-exec --config <abs path> [--stdout-fd N] [--stderr-fd N] [--exec-notify-fd N] -- <argv...>`
runs one traced BUILD step
so that the trace is the whole story: the build tool's `-exec-wrapper` is
`["/abs/kiln","sandbox-exec","--config","/abs/cfg.json","--"]`, with
`KILN_ACTION` (the package `rel_path`) in the wrapper's environment.

```json
{
  "repo_root": "/home/runner/work/repo",
  "home": "/home/runner",
  "tmpdir": "/home/runner/_tmp",
  "ro_roots": ["/usr", "/etc", "/bin", "/lib", "/lib64", "/opt/hostedtoolcache/go/1.26.1"],
  "state_roots": ["/home/runner/.cargo/registry"],
  "masks": ["/home/runner/work/repo/.git"],
  "env_by_action": {"code/packages/go/a": ["HOME=/home/runner", "PATH=/usr/bin:/bin"]},
  "kiln_exe": "/opt/kiln/bin/kiln"
}
```

The new root is an **allowlist**, built on an empty tmpfs. The step sees only
the `ro_roots` (the `image` and `tool` roots of `host-roots.json`, read-only;
a symlink such as `/bin` is recreated), the checkout writable at its own
absolute path, the writable `state` roots, fresh empty tmpfs for `$HOME`,
`TMPDIR`, `/tmp`, `/var/tmp` and `/run`, a minimal `/dev`, and its own `/proc`
(`hidepid=2`). Nothing else of the host is there, because a pathname Unix
socket or FIFO is reachable through the filesystem whatever the mount flags.
An entry may not be, or contain, a directory the sandbox builds itself, so
`/var` and `/var/lib` are refused: list specific subdirectories. `masks` are the checkout's own direct children (`.git`) made empty; a path
outside the checkout is simply absent unless it is under an allowed root, and
the configuration refuses a mask there. The step runs as uid 1000 in a new user
namespace with no capabilities, `no_new_privs` and a seccomp filter (EPERM for
the refused calls of KILN04 section 4.4, for `CLONE_UNTRACED` and for every
`CLONE_NEW*`; ENOSYS for `clone3`; any non-x86-64 ABI is killed). Its
environment is exactly the configured list, standard input is `/dev/null`, and
when it exits (it is PID 1) the kernel kills everything left behind.

- **No network, no host IPC.** The step runs in empty network, IPC and UTS
  namespaces (only `lo`, up), `/run` is empty, `/dev` holds
  only `null`, `zero`, `full`, `random`, `urandom` and `tty`, and it runs in a
  session of its own, so it cannot signal strace. The recorder runs strace with
  `--kill-on-exit` and must make the step's descriptors 1 and 2 pipes.
  It also runs it with `-e signal=all`: strace prints `+++ killed by SIG +++`
  only for signals in that set, so any narrower set would leave a process killed
  by SIGPIPE (or anything else) with no exit line and void the run (KILN04 D19).
- **Tool roots under `$HOME`.** An `ro_roots` entry may lie strictly beneath
  `home` (`~/.cargo/bin`, `~/.rustup`): it is bound after `home`'s tmpfs, at
  the same path. A deeper entry sits in a tmpfs anchor (`~/.cargo`) that is
  sealed read-only once filled, because the kernel refuses to rename a mount
  point but not a directory that merely contains one; a writable state root
  beneath the same anchor (`~/.cargo/registry`) keeps working. An entry that is
  `home` or contains it is still refused.
- **The step's output.** `--stdout-fd N` and `--stderr-fd N` make the root's
  descriptors N (3 or more) the step's 1 and 2, so a recorder keeps strace's
  own standard error apart from the step's output. Each must be open, writable
  and a **pipe**: a file, terminal, socket, device (`/dev/null` too) or
  directory is refused with status 125 before anything runs.
- **The exec listener (`--exec-notify-fd N`, optional, KILN04 D48).** `N` (3 or
  more, after the two output flags) names a connected `AF_UNIX`/`SOCK_STREAM`
  socket the root inherited; anything else (missing, a pipe, a datagram or
  `AF_INET` socket, unconnected) is refused with status 125 before anything runs.
  The root passes it to the init (descriptor 4) and closes its own copy. The init
  installs a SECOND seccomp filter, with `SECCOMP_FILTER_FLAG_NEW_LISTENER` on
  the thread that execs the step (no `TSYNC`; the first filter has none either),
  that answers `USER_NOTIF` for `execve` and `execveat` and `ALLOW` for the rest,
  with its own architecture and x32 checks. It sends the listener over the socket
  (`SCM_RIGHTS`, exactly one descriptor and one data byte, `L`) and closes both,
  so the step holds neither. The first filter's refusals still win (the most
  restrictive verdict does). A listener that cannot be installed or sent refuses
  the step (status 125, message `exec-notify: ...`); a listener that is closed
  when the step execs fails the exec with `ENOSYS`, which the init reports as
  status 125 and `exec-notify: the listener is gone ...` with the step not run.
  Without the option nothing changes and no second filter exists. The
  supervisor that answers the notifications is `kiln record step`'s
  (`internal/exechead`, below); the step 3 sandbox tests use a minimal responder.
- **The exec-head choice is sealed at prepare (KILN04 D48 step 6).** `kiln record
  prepare --exec-head` writes `exec_head` into the sealed binding and `--exec-head`
  into `pre/exec-wrapper.json`; `kiln record step` takes the choice from the seal
  (its own flag can only agree with it, or the step is refused), and `collect` voids a
  run in which any started step disagrees (`exechead-seal`). The census reports the
  choice, per-code counts, supervisor kills and notifications and the Go emittable
  count, and `ci/census_not_clean.py` gates on them for an exec-head shard. The census
  workflow's `exec_head` dispatch input turns it on; such a run is not PR8 evidence.
- **The exec-head supervisor (`kiln record step --exec-head`, KILN04 D48 step 4;
  OFF by default).** Without the flag `record step` is unchanged: no socket, no
  second filter, no `.exechead`, the sidecar's exechead fields empty. With it, `record
  step` makes the socket pair (its end close-on-exec; the other end is strace's
  descriptor 6, and `--exec-notify-fd 6` goes on `sandbox-exec`'s argv), receives
  the listener with a deadline (exactly one descriptor and one `L`; strace holds
  its own copy of the socket, so end of file never signals a lost hand-over), and
  answers every `execve`/`execveat` with CONTINUE. For each it records
  `traces/<sha>/<n>.exechead` (JSON Lines: a header with the kernel, a per-step
  nonce, the action's digest and the step, then one line per notification with
  `tid`, `tgid`, `syscall`, the path the step asked for and a status). A file on the
  step's fresh tmpfs is pinned (opened through `/proc/<tgid>/root` with `openat2`),
  and the line is `confirmed`, with the first 64 KiB of the pinned inode, only when
  `/proc/<tgid>/exe` was SEEN to change to that inode; otherwise `outside`, `gone`,
  `mismatch`, `timeout`, `unpinned`, `fexecve`, `same-image`, `failed`, `overload` or
  `tainted` says why no head is vouched for. The step sidecar (`kiln-record-step/3`)
  binds the file with `exechead_nonce`, `exechead_sha256` and `exechead_bytes`. A lost
  hand-over, a supervisor that stops, a cap that is passed, a stall or a stuck exec
  makes the step unclean. Nothing reads the file yet: consuming it is D48 step 5
  (`exechead.Decode` is the strict reader).
- **Exec-head race fixture completion.** The poller-versus-settle test keeps
  its terminal probe alive on an invocation-owned FIFO until the harness has
  read its actual sidecar record and independently checked its live executable
  identity. The probe reports its own identity and acknowledges the release.
  Per-process count/order controls reject missing, duplicate or reversed pairs.
  This replaces the terminal `/bin/true` exit race without changing production
  observation, refusal rules or timeouts. See
  [the fixture protocol](../../../specs/KILN-exec-head-fixture-completion.md).
- **`prctl(PR_SET_MM, ...)` is refused** (EPERM, every sub-option, the option's
  high 32 bits ignored like the kernel does): it could re-point
  `/proc/<pid>/exe`, which the exec-head confirm will rely on.
- **The strace argv.** `sandbox.StraceArgs(traceFile)` returns the exact
  arguments of the strace that wraps `sandbox-exec` (up to `-o <file> --`), with
  a `-e trace=` set that names every call the filter refuses; a test keeps it in
  step with the parser's table (`trace.SyscallClass`, `trace.RefusedNames`).
- **linux/amd64 only.** Elsewhere the command prints why and exits 125.
- **Needs unprivileged user namespaces.** On hosted Ubuntu runners:
  `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0`.
  Generic Linux CI workers apply this prerequisite when Go packages are
  selected, before PR, shard or full package execution; the strict sandbox
  lanes configure it independently. Setup errors remain fatal.
- The pure parts (configuration, mount plan, BPF program, privilege-drop
  sequence) are tested on every OS. The end-to-end tests are Linux-only and
  skip when namespaces are unavailable.
- CI: the required `kiln-sandbox` job runs one `-count=1` full Sandbox suite
  on every affected PR (a skip is a failure), including real `strace`, the
  grammar cross-check and G1 throughput gate. Repeated probe, restart, signal
  and dying-thread stress runs remain enabled on scheduled and manual full builds.
- Exit status: the step's; 125 when the sandbox could not be built; 127 when the
  step's command was not found.

The design and every decision are in KILN04 section 4.7.

## Record formats and the merge engine (`internal/recfmt`, `internal/recmerge`, KILN04 stage 4)

Stage 4 records traced read-sets in shards and merges them in one job. These two
packages are the pure half (no I/O, no clock). The job that drives them is
`kiln record-merge`, further down:

- `internal/recfmt`: the strict wire formats (shard binding, host facts,
  pre-BUILD inventory, shard header, record line) with decoders and canonical
  encoders, plus `StepsDigest` and `PartitionDigest`. Every decoder refuses what
  a hostile shard could use to hide an observation: a missing key, a null list,
  a duplicate or case-variant key, an unsorted list, a malformed path.
- `internal/recmerge`: `Merge(Input) Result`. It checks the binding of every
  shard (B1-B6), then applies the cross-action rules (M1-M15) to every record of
  every shard and decides, per action, whether it may become a manifest and a
  pass. An unknown write set anywhere voids the whole run; an action that runs in
  several shards is checked in all of them and emitted from the assigned shard
  only. The design is KILN04 section 7.1.

```go
res := recmerge.Merge(recmerge.Input{Run: run, Expected: expected, Shards: shards, Keys: keys, Now: now, Kiln: id})
if res.Emitted { /* res.Manifests and res.Passes go to the ledger */ }
```

`FuzzMerge` (`go test -fuzz FuzzMerge ./internal/recmerge`) compares `Merge`
with an independent brute-force oracle; its seed corpus runs in a normal
`go test`.

`internal/recmerge` does not use `fmt` (KILN18 §3.5.1). The words of every void
cause are constants in its `messages.go`, and `causes.go` joins them with the
values using `strconv`. The causes are part of the verdict (`Result.RunVoid` is
sorted, capped and counted by their bytes), so they are exactly the bytes the
old `fmt` format strings gave, and `TestCauseBytesMatchFmt` holds every builder
to its old format string. The worded manifest reasons are tokens in
`tokens.go`.

## The shard recorder, first part (`internal/record`, KILN04 stage 4a)

The checks the recorder runs on the checkout before any BUILD does (KILN04
section 4.8). The rest of the pre-BUILD phase is `kiln record prepare`, below.

- `record.VerifyTree(root, expectedCommit)` proves the working tree is
  byte-for-byte one commit and returns its id (pass it back later to catch a
  moved HEAD; the root must be the repository's top level; a submodule is an
  error for now; replace refs are off): `git ls-tree -r -z --full-tree <id>`
  equals `git ls-files --stage -z` (path, mode, id,
  stage 0 only); no skip-worktree or assume-unchanged bit and no
  `core.sparseCheckout`; then every entry is `lstat`ed and hashed as a Git blob
  (SHA-1 or SHA-256 by id length) through an `O_NOFOLLOW|O_NONBLOCK|O_NOCTTY`
  open, symlink targets compared, exec bits compared, ancestor directories
  checked for symlinks. Smudge filters, `eol=crlf`, LFS pointers and a FIFO in
  place of a file are all caught. At most 16 paths are named in the error; limits are 1 GiB per file, 20 minutes,
  8 workers.
- `record.Inventory(root)` lists what the commit does not hold, as
  `kiln-record-inventory/1`: a directory with no tracked file is one entry,
  symlinks are never followed, the root `.git` is skipped, the order is byte
  order.
- `legacy.DecodeSteps` / `legacy.ReadStepsFile` strictly decode the build tool's
  `-emit-kiln-steps` file (`kiln-legacy-steps/1`: the lines
  `executor.EffectiveStepLines` returns per package), and `legacy.RecordTmpdir`
  is the `TMPDIR` keys are derived under.

```go
res, err := record.VerifyTree(root, "") // nil error: the disk is the commit
inv, err := record.Inventory(root)       // inv.Paths, ready for recfmt.EncodeInventory
```

## `kiln record prepare` (stage 4 PR 2b-1, KILN04 section 4.8, P1 to P10)

Everything a recording shard does before any BUILD, in `internal/record`
(`Prepare`) behind `kiln record prepare`:

```
kiln record prepare --root <abs> --dir <abs> --build-tool <abs>
                    --shard-index I --shard-count N --job-start <unix seconds>
                    [--strace <abs>] [--git <abs>]
```

It refuses (exit 3, nothing written) unless this is linux/amd64 and a trusted
GitHub run with an image id; every other failure is exit 1. In order, it:

1. checks the paths (canonical, no symlink), hashes the Kiln and build-tool
   binaries and requires them outside the checkout, `tmpdir`, the state roots
   and the `ro_roots`;
2. runs `VerifyTree` (the commit must be `GITHUB_SHA`; it becomes the binding's
   `revision`), then refuses any untracked `BUILD*` path (a disk walk, so a new
   package's BUILD inside an untracked directory is found) and any regular file
   with `nlink > 1`;
3. runs the out-of-tree build tool for the graph, steps and sharded plan, and
   records their digests and the partition digest;
4. writes `host-facts.json` and computes the weak key of every package the
   shard runs from them (the merge recomputes the same keys), one
   `kiln-record-action/3` file per package (it also lists the tool names the
   key pins, `tools`, and the package's `gate`, see below);
5. generates `sandbox.json` (state roots for `~/.cargo`, a closed anchor table,
   `.git` masked, no root overlapping the record directory or `RUNNER_TEMP`),
   scans every `ro_roots` entry for sockets and FIFOs, and runs the sandbox's
   own `CheckHost`;
6. writes `binding.json` and `SEALED` last, exactly as `recfmt` encodes them, and
   makes `pre/` read-only. `pre/exec-wrapper.json` is the build tool's
   `-exec-wrapper`.

Since decision P13 (stage 4 PR 2b-2b-i) `prepare` also seals what a step needs to
classify with no Git: `pre/tree` (`kiln-record-tree/1`, every tracked path of the
verified commit with mode, blob id and, for a link, its text; about 394 thousand
lines, 48 MB, written in a third of a second and hashed in 20 ms) and
`pre/classify.json` (`kiln-record-classify/1`, the host roots and the pinned
ecosystems). `VerifyPre` hashes the tree on every step but decodes it only when a
step classifies (`Pre.Tree`).

**The in-sandbox structure probe (stage 4 PR 2b-2c-2, decision P14).** After
`CheckHost`, `prepare` starts the real sandbox under the real `strace` four times
(`internal/record/probe.go`, `probe_run.go`), exactly as `step` starts a step:
`pipes` (the step's descriptors 1 and 2 are pipes), `walk` (no socket or FIFO
anywhere in the sandbox outside `/proc`, the read-only roots and the checkout),
`shadow` (none beneath a host mount point inside a read-only root, the checkout or
a state root; run only when there is one) and `signals` (a self-check that this
strace prints signal deaths and that `daemon-left` fires for a survivor). Each run
must show no write event, the exact argv, the sealed configuration's digests and
a known init exit line; any failure fails `prepare` with nothing sealed. The
result is the sealed `pre/probes.json` (digest of every trace) and the traces
themselves in `<dir>/probe/` (never sealed, never read by `collect`). Unit tests
inject `Options.Structure`; the real run is the Linux test `TestSandboxRecordProbe`.

**Gates and the toolchain probes (stage 4 PR 2b-2c-3, decision P7).** Each action
file carries a `gate`: the reason the package must not be recorded as a
measurement (the never list, a KILN03 hard reason, a toolchain probe that
disagreed). It is computed by `Traced.Gate`, which shares `gateFacts`/`gateFrom`
with `kiln legacy-plan`, so the two cannot drift. A gated package still runs; its
record carries the gate and the merge never emits it. The toolchain probes run
INSIDE a sandbox (`internal/record/probe_toolchain.go`: plain `kiln sandbox-exec`,
no strace, an empty checkout, no state roots, 60 s each and 10 minutes in all),
never on the host, and their results are sealed in `pre/probes.json`. Unit tests
inject `Options.ProbeRun`; the real run is the Linux test `TestSandboxRecordGates`.

`kiln record step` and `kiln record collect` are the next sections.

**The recorder's PATH and its git.** `git` is resolved once from `--git` (default
`/usr/bin/git`) and every host-side Git call runs that file by absolute path;
the process `PATH` must hold no empty, relative or checkout/tmpdir/record-dir
entry, and is what the build tool gets. `pre/tools.json` records the paths for
`step` and `collect`. The record directory may be `$RUNNER_TEMP/kiln-record`
(beneath `home`): `CheckHost` now refuses a configuration only where a step could
reach it.

One test (`TestRealBuildToolExportsAreWhatPrepareReads`, about a minute) builds
the real build tool and runs it over this repository with the arguments
`prepare` uses; it is skipped with `-short` and in a sparse checkout.

## `kiln record step` (stage 4 PR 2b-2a, KILN04 section 4.8, P12)

The per-step supervisor, in `internal/record` (`RunStep`, `VerifyPre`,
`StepSidecar`) behind `kiln record step`. The build tool runs it once per BUILD
line through its `-exec-wrapper` (the file `prepare` wrote), which appends
`sh -c <line>` and adds `KILN_ACTION`, `KILN_STEP` and `KILN_STEP_COUNT`:

```
kiln record step --dir <abs> -- sh -c <line>
```

It exits with the traced step's status, so the build sees a pass as a pass and a
failure as a failure; 125 when it refused to run the step or could not account
for it; 2 for usage; 3 off linux/amd64. Before running anything it:

1. re-verifies `pre/` against `SEALED` and the binding (every file listed and
   hashed, nothing extra, no symlink, the binding's digests equal the sealed
   files', every action has a sandbox environment), and requires the running
   Kiln and the `strace` of `tools.json` to be the binaries the binding hashed;
2. requires its environment to equal `build_tool_env` plus the three `KILN_*`
   variables (a missing, extra, changed or repeated variable is a refusal; the
   message names variables, never values);
3. requires `KILN_ACTION` to be a planned action, `KILN_STEP` and
   `KILN_STEP_COUNT` to be canonical integers with the count the plan's, and
   the step to be the next one (a step runs once; a second attempt leaves a
   `<step>.rerun` marker and runs nothing);
4. requires argv to be exactly `sh -c <line>`, the working directory to be
   `<root>/<action>`, and free disk above 4 GiB.

Then it runs `strace <sandbox.StraceArgs> kiln sandbox-exec --config
pre/sandbox.json --stdout-fd 3 --stderr-fd 4 -- sh -c <line>` with an environment of
exactly the three variables and the recorded `PATH`, the trace in
`traces/<sha256(action)>/<step>.trace` (created `O_EXCL`, so an action's name is
never a path component), fresh pipes for the step's descriptors 1 and 2 relayed to
its own stdout and stderr, and strace's own two streams kept apart and counted.
`Pdeathsig` makes a killed supervisor take strace with it. It polls the trace every
250 ms and kills strace above 1 GiB or with the disk under 4 GiB, marking the step
`truncated`. It never retries status 125.

Afterwards `traces/<sha256(action)>/<step>.json` (`kiln-record-step/2`, `O_EXCL`)
holds what only the supervisor can know: strace's exit code and signal, whether its
streams were empty, the root's status, truncation, the trace's size and SHA-256,
the times, whether the line matches the plan, `step_netns` (true only when strace
was started with the sandbox command) and `clean`, the supervisor's half of the
tracer-completeness rule (G7), and `seq`, the step's number in the serial order.
It does not classify while an action is still running (see "Serial recording and
classification" below): `kiln record collect` (see "`kiln record collect`" below)
reads these files.

How the trace is written (review of P12). strace does not write the file: it writes
a pipe (`-o /proc/self/fd/5`) and the supervisor reads it, writes
`<step>.trace` and hashes the bytes as it writes them, so the 1 GiB cap is exact,
a write error (`ENOSPC`) kills strace at once (`trace-write-failed`), and nothing
polls; only "free space at least 4 GiB" is checked, before a step starts (a field
of the options). `prepare` creates `traces/`, and `step` is safe against
supervisors that start together. A rerun or out-of-order step always leaves
`<step>.rerun`. `step` holds a shared `flock` on the record directory for its whole
run (`record.LockDir`; `collect` takes it exclusively), asks the kernel to kill
it when the build tool dies, passes the validated `LD_LIBRARY_PATH` to strace,
saves strace's own stderr as `<step>.strace-stderr`, notices a survivor holding any
of the five pipes whatever strace's exit status was, and passes
`--config-sha256` to `kiln sandbox-exec`, which refuses a configuration of other
content. `VerifyPre` also checks every action file against the sealed `steps.json`.
The workflow must start the build tool under `env -i` with exactly
`build_tool_env`, and not consume step output (or wrap it in `::stop-commands::`).

### Serial recording and classification (stage 4 PR 2b-2b-i, P13)

`traced.Classify` resolves paths against the disk, so a record classified after a
LATER action changed a link, directory or file it resolved through would place its
writes wrongly. So the traced build runs with `-jobs 1` and `step` classifies each
action the moment it ends:

- **Serial.** `step` holds an exclusive, non-blocking `flock` on `traces/.serial`
  from before its checks (after the shared lock on the record directory, always in
  that order) until it exits. A step that cannot take it leaves `<step>.overlap`,
  runs nothing and exits 125. Under the lock the sidecar gets `seq` from
  `traces/.seq` (0, 1, 2, ...; a refused step takes none), so `collect` can see a
  gap or an overlap and void the shard.
- **At the end of the action** (its last step, or a step that did not start or
  exited non-zero), still under the lock, `step` starts a child process
  (`kiln record classify-action`, memory bounded by `GOMEMLIMIT` 5 GiB and
  `RLIMIT_DATA` 8 GiB, killed at 10 minutes) which parses the action's traces in the
  sandbox-helper mode, applies the parse half of G7 (the root's exit line equals
  `root_status`; the root's `--config-sha256` and the init's `--sha256`, read from
  the traced `execve` of Kiln, equal the sealed configuration's digest; a status of
  125 is a sandbox refusal exactly when the step's own `execve` is absent) and runs
  `traced.Classify` with the sealed tree, the policy of `pre/classify.json` and a
  **live no-follow disk view** (`LiveFS`: `lstat`, `readlink`, and a read only of a
  regular file opened `O_NOFOLLOW|O_NONBLOCK|O_NOCTTY` whose `/proc/self/fd` name is
  the path asked, at most 64 KiB; no link anywhere in the path is followed and a
  FIFO is never opened). `Tree.Head` returns disk bytes only when they hash to the
  sealed blob id.
- The result is `traces/<sha256(action)>/record.json` (`kiln-record-classified/1`:
  the raw record, `writes_complete`, `steps_run`, `step_netns`, and `parse_ok` with
  its reasons; no raw record when a trace did not parse, never an empty one), or
  `record.failed` (a panic, a crash, the child killed or out of memory, a
  classification over 10 minutes, traces over 2 GiB; the parser's limits are 1 GiB
  and 8 million events per step), both written atomically. A step asked to run
  after its action was classified is refused. **The step's exit status is never
  changed.** `collect` classifies nothing: a missing or failed `record.json` is
  `unknown_writes`.

Tests: a fake `strace` script behind `tools.json` covers every refusal and
outcome on any Unix (`step_unix_test.go`); `TestStepKillingTheSupervisorKillsStrace`
covers `Pdeathsig` on Linux; `TestSandboxRecordStep` (the required `kiln-sandbox`
job) runs `prepare` and `step` for real with the real strace and sandbox, and checks
the last step's `record.json`. `classify_step_unix_test.go` plays canned helper-shaped
traces through the fake tracer and the real parser and classifier on a temporary
checkout, including the motivating case (a tracked link that a later action
retargets: classified at the action's end the path is stable, classified after the
later action it is `unstable-path` and the write set unknown).

### `kiln record collect` (KILN04 stage 4 PR 2b-2b-ii)

```
kiln record collect --root <abs> --dir <abs> --results <abs> --out <abs>
```

Runs once, after the traced build. It writes `--out`, the shard's `records.jsonl`
(a header, then one record per action of the plan); the binding, host facts and
pre-build inventory of the shard artifact are the sealed files of `pre/`.
`collect` classifies nothing and parses no trace; it refuses to believe. It takes the
exclusive lock on the record directory, re-verifies `pre/`, the running Kiln and
the pinned git, and then, per action, proves that what the supervisor left is whole:
every trace re-hashes to its sidecar and ends in a newline, the sidecars are a
contiguous run of steps of the planned lines, `seq` is consecutive, no marker
(`.rerun`, `.overlap`) exists, `record.failed` overrides `record.json`, and the
record is of this action under this sealed directory and counts the steps that
started, which the build tool's `--results` (`kiln-legacy-results/1`) also says.
Whatever cannot be proved is an UNKNOWN WRITE SET: an empty raw record,
`writes_complete: false` and an `unknown_writes` reason, which the merge turns into
a void of the whole run. After the build it runs `VerifyTree` with the commit
`prepare` recorded, `git fsck --connectivity-only` and `Inventory`, and fills the
header's `tracked_changed_unexplained` and `post_inventory_unexplained`; a failure
of any of the three is a void and a non-zero count, never a crash. The shard is
decoded with `recfmt` before it is written, atomically, to `--out`. Before it reads
anything of `traces/`, `collect` creates `traces/.collected`; `kiln record step`
refuses once that exists, so a directory is collected once and cannot grow after.
A package whose recipe is empty (a comment-only BUILD, built 0 of 0) is vacuously
complete, not unknown. Two more header void tokens: `survivor` (a `/proc` scan right
after the lock finds a process of the sandbox still alive after 10 s: it is in
another mount namespace that mounts the checkout, or names the sealed
`sandbox.json` in its command line, or is ours and cannot be read; every record
is then an unknown write set) and `state-preloaded` (the first step of the shard,
sequence number 0, found a state root non-empty and left `traces/.state-preloaded`;
this voids the shard only). Why a post-build check failed is printed as
`post-build problem:` lines (never written to the shard). Exit 1 and
nothing written when `collect` cannot say what the build did (the directory is locked,
`pre/` changed, the results are unreadable); a void shard is still written and the
exit is 0.

Tests: `collect_*_unix_test.go` prepare a real shard on a committed repository and
write what a supervisor would have, then break one thing at a time (every refusal
and void path; the shard is also fed to the merge); `TestSandboxRecordCollect`
(the required `kiln-sandbox` job) runs `prepare`, every step, `collect` and the merge
over five real actions (a clean hit, a failed step, a write the classifier cannot
place, a step run twice, a tracked file changed after the build);
`TestSandboxRecordSurvivor` starts a sandbox of its own, outside `record step`,
and requires `collect` to void the run.

### `kiln record census` (census PR C, KILN04 section 4.8)

```
kiln record census --dir <abs> --out <abs> [--md <abs>] [--records <abs>]
```

A diagnostic, never run during a recording: after a sampled real build it reads
the record directory back (step traces and sidecars, `census.json`,
`record.json`/`record.failed`, and with `--records` collect's header) and writes
a bounded, sanitised summary (`kiln-census-summary/1`, JSON at most 512 KiB, an
optional Markdown rendering at most 256 KiB): the host-path reason histogram,
trace-size and G2 timing distributions, per-action trace bytes against the cap,
the cross-check counts and the recordable share per language. Every input is
read as hostile and every path is quoted for Markdown. Exit 0 clean, 4 on a
cross-check mismatch or allowed divergence, 1 on an infrastructure failure or a
refusal (it never writes inside `--dir`), 2 on usage. Code:
`internal/record/census_report.go`, `census_render.go`, `census_stats.go`.

## `kiln record-merge` (KILN04 section 7.1, stage 4 PR 3a)

One job joins every recording shard, applies the cross-shard rules once and
writes the ledger. Until it runs, nothing can become a manifest or a pass:
`kiln record collect` writes raw records and decides nothing, because section
7's rules span shards (another action's leftover, another shard's write, a
shared port, a daemon).

```
kiln record-merge --root <abs> --graph g.json --steps s.json --plan p.json \
    --shard-count 15 --shard 0=<dir> [--shard 1=<dir> ...] \
    --ledger <dir> --scope shared|local \
    [--repository o/n] [--run-id X] [--run-attempt N] [--revision SHA] \
    [--now <unix>] [--kiln <id>] [--dry-run]
```

The job is a thin wrapper around `recmerge.Merge`, deliberately: every decision
it could make is one `recmerge` already makes and already tests. In order it:

1. **B1** -- proves the checkout is byte-for-byte `--revision`, with
   `record.VerifyTree`. Every digest and key below is computed from that tree.
2. reads the build tool's three exports -- the same three `prepare` seals --
   **once** each, so the bytes hashed for the binding are the bytes parsed, and
   takes their SHA-256 names. The plan is projected onto package paths
   (`record.ParsePartition`); the steps export is already keyed by `rel_path`
   (`legacy.Steps.Lines` is looked up that way), so the plan is consulted only
   to refuse an export naming a package no shard runs.
3. decodes every shard with `recfmt.DecodeShard` from the exact uploaded bytes.
   A symlink, a missing file, a duplicate index or one directory used as two
   shards is an ERROR, never "no observations": a missing artifact must not be
   able to emit.
4. recomputes the keys (`TracedKeys`, below).
5. `recmerge.Merge` -- binding B1-B6 and the cross-action rules M1-M15.
6. writes the ledger, **only** when the run is not void, manifests first.

The exit status is the report: `0` emitted, `1` the job is broken (an input
could not be read or decoded), `2` usage, `3` this run may not write the ledger
it was asked for, `4` **the run is void** -- a result, not a malfunction, so a
CI job can tell "the recorder is not sound yet" from "the merge job is broken".

**The keys (`TracedKeys`).** `recmerge.Keys` over `legacy.Traced` -- the same
implementation `prepare` records with and `legacy-plan` plans with, so there is
one key algorithm in the repository and this type only adapts it. It builds one
`*legacy.Traced` per **distinct** host-facts value (a full build has thousands
of actions but a handful of distinct image/root/home/environment tuples, and
`legacy.Traced` memoises its digests), cached by the facts' canonical encoding.
A shard's own weak key is never trusted: the merge recomputes W from the
shard's facts and `recmerge` refuses the shard when they differ (B3).

**Trust.** The authority is the real `host.Detect` verdict -- there is no
`--trusted` flag, because that would be the stray `true` the `Authority`
interface exists to prevent. `--dry-run` needs neither a ledger nor trust and
writes nothing.

## Lookup in the plan (`kiln legacy-plan --ledger`, KILN04 stage 5a)

```
kiln legacy-plan --graph g.json --out plan.json --root . --os linux \
    --ledger <ledger-dir> --scope shared|local [--executor-arg -flag=value]...
kiln explain --plan plan.json <package>
```

Shadow only: it reports predicted hits and **skips nothing**; without
`--ledger` the plan is unchanged. Each Linux package gets one result (other
OSes: `untraced-os`):

- `ineligible:<reason>`: the never list, a KILN03 hard reason or precondition,
  a `probe-mismatch`/`probe-timeout`/`probe-refused` (with `--probe`), or a
  refused weak key such as `host-unknown`. Gating is applied **first**, before
  any key or ledger read, because the traced keys carry pins only.
- `no-manifest`: nothing recorded under the weak key.
- `hit`: a retained manifest (newest first, at most 4) whose strong key, from
  the entries' **current** digests, has a pass. The manifest id and pass record
  are shown.
- `miss`: otherwise. Manifests store names, not digests, so the *first
  differing entry* cannot be computed; a miss lists each manifest tried, the
  strong key looked up and every entry with its state in this tree (`present`,
  `absent`, `directory`, `no-package`, `not-directory`). That is a description,
  not a diff.

Each package with manifests also lists `outside_static_closure`: traced `pkg:`
entries the old graph does not know about (bugs in the old graph). The
histogram counts every class and those packages.

`--ledger` is refused with `--source folder` (a plain folder cannot vouch for a
clean tree). The weak key contains `kiln:root` (the absolute `--root`) and
`kiln:executor-args` (the `--executor-arg` flags), so they must match the
recorder or every lookup says `no-manifest`. Skipping (M3) must run Kiln and its
policy from the base revision; this stage reads whatever tree it is given. See
KILN04 section 9.1.


## Native request audit receipt (KILN14)

`internal/nativeaction.MakeNativeRequestReceipt(prepared, products, expected)`
returns a canonical completion-time audit document for both build and test.
The caller supplies an independent, stable `Request`: package/target and
plan/BUILD/runner identities, full source modes, ordered step argv/cwd identities,
and original test-product identities and initial modes. Any mismatch refuses
with nil output and an error. Caller inputs must remain exclusively unmodified
during the synchronous call; the encoder retains no caller memory.

The encoder calls `Prepared.Complete` once, validates the expected request,
preflights both existing KILN13 action-key budgets and the entire new document,
then computes keys and emits bytes from that one owned completion. The new
`kiln.native-request-audit.v1` document is at most 256 KiB including its final
LF. Existing completion allocations occur before request comparison; encoded
byte budgets are not a total heap/RSS bound. Only builtin Linux/amd64 captures
are admitted, with the existing typed capture limits and no new tool tags.

This pure API performs no host operation and has no CLI or consumer caller.
The internal `nativecapture` package also provides scalar plan and effective
argv identity helpers as a provider foundation. Plan identity runs full plan
preflight, including the shared preimage limit; argv identity validates only
its own name and operands. Both use borrowed inputs, which callers must not
mutate concurrently during projection. These helpers do not acquire caller
assertions or activate CLI/output behavior.
Successful completion validates supplied producer assertions; it does not prove
native execution, tests, quiescence, cleanup, truth, authentication, or freshness.
It grants no cache lookup/restore/skip, site, Warrant, or SDK authority. Existing
`MapNativeAction`, KILN11 legacy receipts, and action-key semantics remain intact.
See [KILN14](../../../specs/KILN14-native-request-audit.md) for the exact typed
contract and the complete normative byte vectors.

A private, default-off native request audit consumer now derives expected facts
from caller-owned frozen plan and staging inputs, seals transferred products,
and compares them after successful cleanup before publication. Existing command
and public wrappers continue to use legacy behavior. This is a consistency
assertion only; it grants no execution proof, cache, host, SDK, site, or Warrant
authority.

The exec-head tests also cover abort before listener hand-over without namespaces:
a pipe passed through the real hand-over must reach EOF before final cleanup.
This complements the real-kernel sandbox tests; it does not replace them.

The mid-step abort fixture uses a confirmed-record completion gate rather than
a startup sleep: the next exec is released only after the listener is closed.
