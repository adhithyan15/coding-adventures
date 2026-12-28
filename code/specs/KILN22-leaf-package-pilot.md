# KILN22 — Leaf-package pilot: `typescript/lz77` builds on Kiln with plugins, without BUILD files

Status: **draft r5 for owner review.** Specification only; no code lands with it.
The trust rule (§7.2) and the judge rule (§5) are confirmed by the owner.
Revision r6: slice 2 as built (§9.1). The macOS leg runs daily, not per
change, because the repository now refuses a macOS runner on a pull request or
a push (§14, Q11); the sabotage run is not yet in the marker.
Revision r5: owner decisions P28-P30. Kiln's inputs and outputs are listed
explicitly, with tombstones for removed files (§3.4, §3.6); the compiler gets
exactly that list; slice 1d's host-side differences are written in (§3.2, §4).
Revision r4: owner decisions P20-P26 and the derived P27 (the "CI gate" as the
required check, Warrant host ports, one Go `Judge`, the test runner's own
dependencies), the KILN04 tracer spike (§4.4), and `never-pass` as a preload.
Revision r3: owner decisions P17-P19 (a check outside the pull request before
any skip; our test tooling is part of the judge; `never-pass`).
Revision r2: owner decisions P6-P16; review findings on change shards, vacuous
test runs, parallel merges, record trust, engine identity, action dependencies
and who judges a pull request.

File and line citations are to `origin/main` at `dd583163548`. Node behaviour
described as "observed" was run on Node 22.23.5, Linux, on 2026-12-23.

## 1. Intent

### 1.1 The owner's words

> "keep going with the loop. We can start with a leaf node package in
> TypeScript and start from there rather than with something like IIR. It is
> way too entrenched. Start with the leaf nodes. Prove out that we are able to
> get Kiln plus plugins to avoid rebuilding things. You can start removing the
> BUILD files out so that go build tool no longer knows about it"

> "The append only changelogs should store hashes of files and that is how we
> figure out what has changed or not changed across runs."

> "Please also make sure that for any packages you do choose, we meet and
> exceed the VER backlog and prove out to the best of our abilities that CWE
> classes are not possible or they are very difficult to exploit."

> "I am the admin and I do not merge PRs anymore. All of them self merge after
> going through rigorous CI gates."

> "I would start with open, tested, exempted and figure out how to land proving
> tools for it as a fast follow."

> "You can ignore other implementations. We will probably have to go through
> this exercise in all the other languages. We also probably have to write our
> own implementations in Lisp and Twig and our own languages too."

> "make sure that we are bumping up the code coverage bar from 80% to 95% and
> that involves both line and branch coverage."

> "We have our own test/bootstrap for Node."

> "yes, build the gate from the base branch."

### 1.2 Decisions this spec implements

| # | Decision |
|---|---|
| P1 | The pilot package is [`typescript/lz77`](../packages/typescript/lz77/README.md) |
| P2 | A minimal slice of the [KILN17](KILN17-plugin-pipeline.md) plugin core plus an npm/TypeScript plugin. Kiln itself never learns npm or TypeScript |
| P3 | An action is skipped only on Linux, only when its reads are traced and nothing it read changed. An undeclared read is an error. macOS and Windows always run everything |
| P4 | The package's committed, append-only change log stores the content hashes of each action's input files. It is the only record across runs: no external cache, no ledger store |
| P5 | The package climbs the [VER00](VER00-verified-shipping-program.md) §3 ladder, with per-class CWE evidence. No rung is reported passed when it was not run |
| P6 | The trust rule is confirmed, including "a new record is required only when an action's hashes differ from base" |
| P7 | A truncated stream is a typed error everywhere: in [CMP00](CMP00-lz77.md), in the lz77 Warrant file and in TypeScript now |
| P8 | No pull request is merged by hand or past a red gate; all self-merge after CI |
| P9 | CWE-400, 409, 190 and 704 are "open, tested, exempted" until TypeScript E5 proof tooling lands (issue #22588). Never reported as passed |
| P10 | TypeScript only. Other ports and future Lisp, Twig and own-language implementations are separate later work (issue #22587) |
| P11 | At least 95% line **and** at least 95% branch coverage, as a gate |
| P12 | Tests run on `typescript/test-bootstrap`, properties on `typescript/pbt`, fuzzing on `typescript/fuzz`. No third-party test tooling |
| P13 | Everything that decides a skip or a record is built from the base commit (§5) |
| P14 | Warrant files live under `code/specs/contracts/<contract>/`; lz77's is `code/specs/contracts/lz77/lz77.warrant` |
| P15 | A back-reference before the start of the output is the typed error `OFFSET_OUT_OF_RANGE`, never partial output |
| P16 | Strict decoding only: trailing bytes and offsets beyond the 4096-byte window are typed errors. There is no lenient mode |
| P17 | "Check defined outside PR": before anything is skipped, a required check the pull request cannot edit must be in place (§5.5) |
| P18 | `test-bootstrap`, `pbt` and `fuzz` are part of the judge (§5.1) |
| P19 | `test-bootstrap` gets a `never-pass` mode in which every `expect` fails; the gate runs lz77's suite under it and requires failure (§4.2) |
| P20 | The required check is the existing "CI gate", which the §5.5 guard feeds. No new repository setting |
| P21 | In lz77, a literal (length 0) with a non-zero offset is `OFFSET_OUT_OF_RANGE` |
| P22 | Host services are Warrant host-capability contracts; code receives narrow interfaces and only the entry wires real ones. The specification is VER38 (draft, PR #22599) |
| P23 | Running and judging unit tests is an npm-plugin action with one Go `Judge`; lz77's hand-written `coverage_gate.mjs` is retired. The test-bootstrap CLI is rebuilt on `cli-builder` |
| P24 | `test-bootstrap` is a library with no dependencies; `test-bootstrap-cli` is a separate composition package; the CLI's runtime closure is tested from outside it |
| P25 | Those test programs are `code/programs/typescript/<pkg>-test-cli`; `state-machine`, `directed-graph` and `cli-builder` get Warrant contracts and climb the VER ladder |
| P26 | No factory for host ports; `required_capabilities.json` stays until a base-built check refuses wider grants; test files get an empty environment everywhere |
| P27 | **P27 (derived from P24, coordinator, 2026-12-23):** packages in the test runner's dependency closure (test-bootstrap, pbt, fuzz, and test-bootstrap-cli's closure) never depend on a `*-contracts` package, not even type-only, because contract test kits run on test-bootstrap. They keep in-package mirrors of host interfaces, drift-checked against the `.warrant` files. |
| P28 | **P28, VER38 answers (2026-12-23).**<br>- Q7, "Inject a pathKind function": cli-builder takes an injected `pathKind(path) -> file\|dir\|missing` from its composer. Without one, it refuses `file` and `directory` arguments.<br>- Q2, "*.host.* files for now": real adapters live in `*.host.ts` files, the only files the source scan lets touch Node. They move to an implementation package used by `*-composition` once two programs share one.<br>- Q3, "Keep them in host files": `node:test` and `async_hooks` get no Warrant ports, and stay confined to host files. |
| P29 | **P29 (owner, 2026-12-23), "Declare fs:read \"*\" now":** cli-builder declares `fs:read` with target `*` as an honest interim declaration, until P28 (spec text and an injected pathKind) removes both reads. |
| P30 | **P30 (owner, 2026-12-23, verbatim):** "Inputs and outputs have to be explicitly tracked for Warrant. I would say use the changelogs as we talked about to keep track of what files are needed and what files are not. You can add a tombstone to a file that is no longer needed and delete. I wouldn't simply rely on TSC or others to figure out what to build. You have to make that list explictly". This came in answer to the orphan-file question, and it rejects both the `fs:list` directory scan and building from the entry point. **Owner correction, same day: "I meant Kiln not Warrant"**, so the rule is that inputs and outputs must be explicitly tracked for Kiln.<br>- Under Kiln, the change-log declarations list every source file; a removed file gets a tombstone record, then is deleted.<br>- The Judge (through Kiln's own `Lister`) refuses any tracked file that is neither declared nor tombstoned, and any declared file that is missing.<br>- The compiler gets exactly the declared list, never a glob or reachability.<br>- Interim, for packages not yet on Kiln: an explicit hand-written list, one source of truth, checked against `git ls-files` by the BUILD. It moves into change-log declarations when the package joins Kiln. |

The P27-P30 rows are copied from the coordinator's decision record. P30's
owner sentence names Warrant; the owner corrected it the same day to Kiln, and
both are quoted. So the file list of §3.4 is **Kiln's input record**. It is not
a requirement on Warrant contracts.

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
| Tests | `node:test` directly, over `tests/lz77.test.ts` and `tests/hostile_headers.test.ts` (39 tests) |
| BUILD | `npm ci --quiet`, `npm run build`, `npm run test:coverage` (80% line gate) |
| Coverage, observed | 100% line, 96.88% branch on `src/lz77.ts` |
| Platform overlays | none, so Windows and macOS run the same `BUILD` |
| `required_capabilities.json` | **absent** |
| Published | no `typescript/lz77` release tag; the npm registry answered 404 on 2026-12-23 |

### 2.2 Kiln today

- The only native planner reads a `BUILD` file marked `kiln 1`
  (`code/programs/go/kiln/nativeplan.go:111-142`). It refuses platform
  overlays and unmarked files, so it cannot plan a BUILD-less package.
- The native execution profile admits only static ELF tools: `PT_DYNAMIC` and
  `PT_INTERP` are refused (`nativebuild_linux_amd64.go:1250` and `:1252`;
  [KILN05](KILN05-native-bootstrap.md):152-153). **Node is dynamically linked**,
  so it cannot enter that profile.
- `ci/change_shards.py` replays [KILN07](KILN07-changelog-package-pilot.md)
  shards. It treats every `kiln-*` file in `CHANGELOG.d/` as a shard that must
  be named `kiln-<sha256>.json`, and `validate_change` accepts only `@recipe`
  and flat file names as keys.
- `ci/declared_package.py` is the KILN07 adapter, bound to `go/bitset`.
- `internal/sandbox`, `internal/traced` and `internal/record` implement
  [KILN04](KILN04-traced-read-sets.md) tracing and recording; KILN04 records
  only on trusted forced full builds (line 152).
- There is no plugin, hook or step code. KILN17 is a draft.

So the pilot needs a new, small execution path. It does not widen the KILN05
native profile.

## 3. The plugin boundary (P2)

### 3.1 What the core knows and what the plugin knows

| Core (`kiln`) | npm plugin (`code/kiln/plugins/npm`) |
|---|---|
| tracked files, content hashes | what `package.json` and a lockfile mean |
| replay of the change log | which argv a rule name such as `ts-build` means |
| staging, running argv, tracing | the Node tool pins, tool root and environment pairs |
| records, the skip rule, the report | how to read a test runner's and a coverage tool's output |
| the neutral fields `tools`, `tool_roots`, `dependency_roots` | which paths Node or `tsc` probe by habit |

The core handles only paths, bytes, argv, environment pairs and digests. All
Node knowledge sits in the plugin: the `UV_USE_IO_URING=0` pair, the
`node --version` and `npm --version` probes, the Node installation directory
as a tool root, and `node_modules` as a dependency root.

Acceptance: a test fails if a string literal in a non-test Go file of a core
package contains `package.json`, `npm`, `tsc`, `typescript`, `node_modules` or
`UV_`, or is exactly `node`. Only the one assembly file that imports the plugin
is exempt. (String literals, because "node" is also a graph term.)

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
    Judge(action Action, result TestRunResult, read Reader, list Lister) (Verdict, error)
}
```

- `Reader` serves only files that are in the tracked listing of the candidate
  directory or are declared inputs.
- A `Fragment` holds `tools` (name, version pin, probe argv), `tool_roots`
  (host directories the tools may read), `dependency_roots` (directories a
  fetch fills) and `actions`: `{name, rule, kind: fetch|exec, argv, env,
  inputs, absent, uses, outputs, network}`.
- `Judge` turns a `TestRunResult` `{status, tap, lcov}` (with §4.5's raw
  range coverage and built files) and the package's
  sources into `{passed, tests, failures, line_coverage, branch_coverage}`.
  Parsing output is language-specific, so it lives in the plugin. It is the one
  canonical judge (P23). An output it cannot parse is a failure, never a pass.
- The core runs every argv without a shell. `tsc` and `npm` are started as
  `node <script.js>`, which works on Windows without `.cmd` shims.

**Host ports (P22).** The `Judge`'s host side is three VER38 contracts, and it
gets no other host access:

| Contract | Gives | Bound by the core to |
|---|---|---|
| `host-text-read` | the text of files fixed in advance | the package's tracked files and the declared inputs outside it, by key |
| `host-entry-list` | names and kinds, links not followed | the package's tracked files |
| `host-test-run` | `TestRunResult {status, tap, lcov}` | the runner and test files the plugin's fragment names, with an empty environment |

`Reader` is `host-text-read` and `Lister` is `host-entry-list`. They serve the
**tracked** files, not the staged tree. The staged tree holds only declared
inputs, so a listing of it could never show an undeclared file (§3.6): the
tracked listing is stricter. The bytes judged must still be the bytes that ran:
if a file the Judge reads was staged, its hash must equal the staged hash, or
the action fails. The plugin stays
pure: the core runs the tests through its `host-test-run` adapter, under the
tracer, and hands the result to `Judge`. Every Node flag, the `never-pass`
preload included, comes from the plugin's fragment, so §3.1 still holds. There
are no factory ports (P26). Until Warrant emits code, the Go interfaces are
hand-written mirrors under `code/packages/go/host-*-contracts`, tied to the
`.warrant` files by VER38's drift check.

### 3.3 Mapping onto KILN17's hooks

| Pilot step | KILN17 hook (§4.2) | Pilot's implementation |
|---|---|---|
| discover | `discover` | Core lists the directories named by ownership markers (§8.2). No whole-repo discovery |
| claim | `claim` | `Pack.Claim`: exactly one pack, else an error |
| declare | `declare` | Core replays the log's `@actions:` keys |
| expand | `expand` | `Pack.Expand` supplies argv and tool pins for each declared rule |
| run | *no such hook* | KILN17 has `exec` steps run by the core. The core runs them |
| verify | `verify` | Property, fuzz, bounds, benchmark, audit and sabotage actions. They add actions and no edges into existing ones |
| judge | part of each `exec` step's evidence | `Pack.Judge` |

`assure`, `gate`, `cutoff`, `export`, `render`, `extend`, the memo and the CAS
are not built.

### 3.4 Declarations come from the change log

A package's files and actions are declared in `CHANGELOG.d/kiln-<sha256>.json` shards of
the KILN07 `kiln-change/1` format, under `@actions:action:<name>` keys as
proposed by VER37 §8.2 (draft, PR #22565; not on `main`).

```json
{"key":"@actions:action:unit","previous":[],"value":{"rule":"ts-node-test",
 "inputs":["src/index.ts","src/lz77.ts",
           "tests/lz77.test.ts","tests/hostile_headers.test.ts",
           "tsconfig.json","tsconfig.unit.json","package.json","package-lock.json",
           "../../../specs/contracts/lz77/lz77.warrant"],
 "uses":["install","dep:test-bootstrap"],
 "outputs":["dist-unit/src/index.js","dist-unit/src/lz77.js"],
 "tests":["SpecVectors > empty input produces no tokens"],"removed_tests":[],
 "why":"Unit tests with the 95% line and branch gate."}}
```

(`tests` and `outputs` are shortened here; they list every test name and every
file the compiler writes.)

**Every file is listed by path (P30).** This is how Kiln knows its inputs and
outputs: a person writes them down. No glob, directory scan or import
reachability adds one.

- Every tracked source, test, config and document file of the package has its
  own key, `@file:<package-relative path>`, with the value `{"role": r}`, where
  `r` is `source`, `test`, `config` or `doc`. The only files without a key are
  the log itself, in these exact shapes under `CHANGELOG.d/`:
  `kiln-<sha256>.json`, `pilot/run-<sha256>.json`,
  `pilot/revoke-<sha256>.json`, `_meta.md` and `<digits>-<name>.md`.
- An action's `inputs` are exact paths. Each one inside the package must be a
  live `@file:` key. One outside it (the Warrant file, `tsconfig.base.json`) is
  an exact path too, and the only ones allowed are the judge's (§5.1) and the
  package's own contract.
- An action's `outputs` are exact paths. A file written and not listed fails the
  action; so does a listed file that was not written.
- A fetch's `node_modules/**` is the one pattern allowed, in the `outputs` of
  an `npm-ci` action only. Its contents are fixed by the lockfile, a listed
  input with an integrity hash per package (§14, Q12).
- A `dep:` action does not copy its dependency's file list into lz77's log. It
  lists the dependency's `tsconfig.json`; the pack adds exactly the paths in its
  `files`, read from base (§5.1), and the core accepts no other addition. That
  list is the interim one below, so there is one source of truth.

**Removing a file is a tombstone, then a delete.** A tombstone is a change on
the file's key whose `value` is `null`, naming the current change in
`previous`. The same pull request deletes the file. Re-adding the path needs a
new change whose `previous` names the tombstone.

```json
{"key":"@file:src/old.ts","previous":["<id of the declaration>"],"value":null}
{"key":"@file:src/old.ts","previous":["<id of the tombstone>"],"value":{"role":"source"}}
```

**The interim rule, for a package not yet on Kiln** (today the three
`<pkg>-test-cli` packages of §10.7): a hand-written list in `tsconfig.json`
`files`, with no `include` patterns. Its `BUILD` compares that list with
`git ls-files` in both directions for every `.ts` file under `src/` and
`tests/`, and fails on any difference. The check receives the two lists through
narrow ports, with a planted control for each direction. When the package joins
Kiln, the list moves into `@file:` declarations.

**The reducer needs an extension.** Both reducers, today's Python one and the
pilot's Go one, must:

1. accept a key `@actions:action:<name>`, where `<name>` matches the existing
   `NAME` pattern (one `:` allowed, for `dep:pbt`), with a value that is
   `null` or an action object with exactly the fields above;
2. accept a key `@file:<path>`. The path is at most 200 characters; each
   `/`-separated segment matches `[A-Za-z0-9_.-]+` and is not `.` or `..`. The
   value is `{"role": r}` with a role above, or `null`. A `null` with an empty
   `previous` is refused: a tombstone must name what it removes;
3. refuse `*`, `?` or `[` in an action's `inputs` or `outputs`, except the
   fetch output above;
4. return all of these values from `replay` alongside KILN07 file facts;
5. ignore keys starting with `@` in `verify_files` and `changes_for`, so a
   file comparison never tombstones an action or a file key.

**Folding tombstones.** Each `@file:` key is folded like any other: the value of
its one tip. An object tip means **declared**, a `null` tip means
**tombstoned**, and an absent key means never declared. `replay` keeps the
`null` entry, and KILN12 compaction must keep it too. A change's identity is the
SHA-256 of its canonical JSON, so copying the original declaration back gives
the old identity, already replaced by the tombstone: the path stays tombstoned.

Per-key predecessor chains, `null` tombstones and
[KILN12](KILN12-change-checkpoint-descriptor.md) compaction are unchanged, and
`go/bitset`'s golden output must not change. No existing spec text is edited.
The Go replay is checked against the extended Python one with golden vectors,
one file read by both (A is a declaration, T a tombstone):

| Vector | Changes | Both reducers give |
|---|---|---|
| declare | A(`previous:[]`) | declared |
| tombstone | A, T(A) | tombstoned |
| re-add | A, T(A), B(T) | declared |
| copied-back declaration | A, T(A), A again in another shard | tombstoned |
| re-add not naming the tombstone, new role | A, T(A), B(`[]`) | error: two tips |
| tombstone of nothing | T(`[]`) | error |
| concurrent delete and change | A, T(A), B(A) | error: two tips |
| the fork resolved | A, T(A), B(A), C(B and T) | C's value |
| missing predecessor | T(unknown id) | error |
| bad path | `..`, a leading `/`, a backslash or `*` in a key | error |
| glob input | an action with `src/**` in `inputs` | error |

Forked action tips and malformed action values have vectors too.

Run records and revocations are **not** shards and do not use the `kiln-`
prefix. They live in `CHANGELOG.d/pilot/` (§7.1), which both reducers ignore.

### 3.5 The actions

In this table `src` means the declared `source` files, and a dependency's
`files` means its listed paths (§3.4). No cell is a glob.

| Action | Kind | Runs | Inputs (beyond `package.json`, `package-lock.json`) | `uses` | Slice |
|---|---|---|---|---|---|
| `install` | fetch | `npm ci --ignore-scripts` | each `file:` dependency's `package.json` | | 1 |
| `dep:test-bootstrap` | exec | `tsc`, from base's sources (§5.1) | its `tsconfig.json`, `../tsconfig.base.json`, its `files` | its fetch | 1 |
| `build` | exec | `tsc` | `src`, `tsconfig.json` | `install` | 1 |
| `unit` | exec | `node …/tsc`, then `node --test` with coverage | `src`, the two unit test files, `tsconfig*.json` for unit, the Warrant file | `install`, `dep:test-bootstrap` | 1 |
| `sabotage` | exec | the `unit` tests under the `never-pass` preload (§4.2) | as `unit` | as `unit` | 1 |
| `dep:pbt`, `dep:fuzz` | exec | `tsc`, from base's sources (§5.1) | each one's `tsconfig.json`, `../tsconfig.base.json`, its `files` | its fetch | 4 |
| `dep:analyzer` | exec | `tsc` of `ca-capability-analyzer` | its `tsconfig.json`, its `files` | its fetch | 4 |
| `dep:rank-statistics`, `dep:microbenchmark` | exec | `tsc` | each one's `tsconfig.json`, base config, its `files` | its fetch; microbenchmark uses rank-statistics | 4 |
| `integration` | exec | public-export tests against `dist/` | `tests/integration.test.ts`, its tsconfig | `build`, `install`, `dep:test-bootstrap` | 4 |
| `property` | exec | property suite | `src`, its test and tsconfig, the Warrant file | `install`, `dep:pbt`, `dep:test-bootstrap` | 4 |
| `fuzz` | exec | fuzz campaign | `src`, its test and tsconfig, its corpus | `install`, `dep:fuzz`, `dep:test-bootstrap` | 4 |
| `bounds` | exec | counted-work assertions | `src`, its test and tsconfig | `install`, `dep:test-bootstrap` | 4 |
| `bench` | exec | counts and reported timings | `src`, its program and tsconfig | `install`, `dep:microbenchmark` | 4 |
| `audit` | exec | capability and CWE analyzer | `src`, `required_capabilities.json` | `dep:analyzer` | 4 |

- Every dependency's `package.json` and lockfile are inputs of its fetch and
  its build.
- A **fetch** action (`install`, and `install:<name>` for each dependency) is
  the only kind with network access. It is never skipped or recorded; it runs
  when an action that uses it runs. `--ignore-scripts` is used everywhere, so
  no package's install hook runs.
- Each test action has its own tsconfig (below).

### 3.6 The file list is checked, and it is the compiler's input

**Three judge rules compare the list with Kiln's own `Lister` of the package's
tracked files** (§3.2), from the head's tree and declarations:

| Code | Fails when |
|---|---|
| `undeclared-file` | a tracked file has no `@file:` key and is not one of §3.4's log shapes |
| `declared-file-missing` | a declared path is not tracked as a regular file |
| `tombstoned-file-present` | a tombstoned path is tracked |

They concern paths only, so the core applies them. They are part of the
base-built judge and run **on every gate run and every host, before any skip
decision**: a new file that no action reads changes no digest, so a check tied
to an action would be skipped with it.

**The compiler gets exactly the declared list (P30).** `tsc` is never given
`include` globs, and reachability from `index.ts` never decides what is built.
Kiln must know every input: a file the compiler found by itself would be in the
build and in no record, and a file nothing imports would sit in the package
with nobody saying whether it is needed.

- Every compile `tsconfig` states `files`, and neither it nor anything it
  `extends` has a non-empty `include` or `exclude`.
- The list is committed, and the pack **checks it against** the declaration
  rather than generating it, since an action may not change a staged input. The
  `.ts` paths in `files` must equal the `.ts` inputs, inside the package, of the
  actions that compile with that config. Every `source` file is an input of
  `build`, every `test` `.ts` file of some test action, and every file under
  `src/` has the role `source`. Otherwise planning fails
  `compile-list-mismatch`.
- `tsc` also follows imports out of `files`. The staged tree stops that: an
  imported file that is not a declared input is not there, and the compile
  fails. Type declarations from `node_modules` come from the locked fetch.

## 4. Running an action

1. **Stage.** The core copies the action's declared inputs and the outputs of
   the actions it `uses`, and nothing else, into an empty work root at their
   repository-relative paths ([KILN00](KILN00-kiln-build-system.md) §9.2). A
   README that is not an input is not there.
2. **Hash.** Every staged file is hashed before the action and again after it.
   Any change, addition outside outputs and tmp, or deletion fails the action.
   The record's hashes are these **staged bytes**, so what is recorded is what
   ran, whatever `.gitattributes` does to a checkout.
3. **Environment.** Built from nothing, in interactive runs as in CI (P26).
   Every command gets a `PATH` of only the probed tools' directories, `HOME` and
   temporary-directory variables pointing at the run's scratch directory, the
   `C.UTF-8` locale and the rule's pairs. On Windows, `SystemRoot`,
   `SystemDrive`, `windir`, `ComSpec` and `PATHEXT` are copied from the host,
   because programs do not start without them; these five are the only values
   inherited by an `exec`. Only a fetch also gets the proxy variables and the
   names its pack declares (`NODE_EXTRA_CA_CERTS`).
4. **Tools.** The plugin's probes must equal the pins, or the run fails. The
   repository pins Node `22.23.5` in `mise.toml:25` and `ci.yml`.
5. **Trace (Linux amd64).** Every `exec` action runs under the KILN04 tracer.
6. **Judge.** `Pack.Judge` produces the verdict (§4.2).

### 4.1 How Node, a dynamic tool, is admitted

Not through KILN05. The pilot profile admits it the way KILN04 §5.3 admits
host tools:

| Read is under | Allowed because |
|---|---|
| the work root: a declared input, a declared-absent path, a dependency root, a `uses` output, the action's own outputs and tmp | declared |
| the Node installation directory | a `tool` root, identified by the pinned version |
| `/usr`, `/etc`, `/lib*`, and the `ephemeral` entries of `host-roots.json` (`/dev/null`, `/proc`, `/sys`) | an `image` root: the runner image |
| anything else | `KILN_UNDECLARED_READ`, the action fails |

A lookup of a missing path is an observation too. Node and `tsc` make some out
of habit. None reads content, and only these shapes are allowed:

| Lookup (observed by the spike, §4.4) | Rule |
|---|---|
| `package.json`, `node_modules`, `node_modules/@types` in a repository directory above the package; `tests/package.json` | the plugin lists each exact path as `absent` |
| `<package>/<option text>`: Node stats an option such as `--test-coverage-exclude=tests/**` as a path | the plugin lists one `absent` path per option in the argv |
| the same three names in a directory above the work root, and a stat of that directory itself | allowed only when the answer is "not found" (or, for the directory, it is an ancestor of the work root). Anything found there fails |
| TypeScript's case probe: an upper-cased spelling of the path to its `_tsc.js` | that one computed path, only when "not found" |

An `absent` path is recorded as `null` in `files` (§7.1), and an action fails if
one exists. So creating `code/packages/package.json`, which could change how
Node reads every module below it, changes the digest.

**Why not the KILN04 classifier's rules.** The classifier accepts all these
lookups, because in KILN04 an absent in-repository path is covered by the digest
of the package tree around it. A pilot record has no such digest: a lookup that
is not listed is in no key, and a file appearing there would be skipped over.
The closed list is stricter and still works, since the set is small and the
plugin can compute it. A new shape fails the action until the plugin names it.

A network call in an `exec` action, an incomplete trace, or a write outside the
outputs and tmp fails the action.

This gives **verified declarations, not hermeticity**. The shared libraries of
the runner image are not part of any key. The level claimed is at most
KILN18's H1.

### 4.2 Test tooling, and what counts as "the tests ran"

Test files import `describe`, `it` and `expect` from
`@coding-adventures/test-bootstrap` (P12), a `file:` dev dependency. They
import no `node:` module. Properties use `typescript/pbt` and fuzzing uses
`typescript/fuzz`.

**What test-bootstrap does on `main`** (observed at `dd583163548`). `describe`
and `it` are thin wrappers over `node:test`, so a test file's report is Node's
TAP (version 13 when piped). Its CLI, given test files, runs `node --test` on
them and ignores `--sabotage`, `--reporter`, `--filter` and `--bail`, so
`--sabotage always-pass` exits 0 on lz77's tests. The CLI also cannot pass
coverage flags. So the actions run `node --test` directly, not through the CLI.

**`never-pass` is a preload (P19).** Slice 1 adds it to test-bootstrap. The
`sabotage` action runs

```text
node --import @coding-adventures/test-bootstrap/never-pass --test …
```

and every test-bootstrap assertion then fails, negated or not. The mode is not
read from the environment and can be set only once. The preload and the tests
**must resolve to the same copy** of the library: both resolve it from the
package's `node_modules` in one staged tree. With two copies the tests pass, and
the action fails.

A nonzero exit is not enough, since one real assertion causes it. `Judge`
passes `sabotage` only if the reported names equal the declared `tests` and
**each one**:

1. is `not ok`;
2. has no `# TODO`, no `# SKIP` and was not cancelled;
3. carries `# tf-never-pass: asserted "<name>"`, which says the test's own body
   reached an assertion (grammar: TF01a §6.1). A missing marker never counts.

`<name>` is node's full name, suites joined by ` > `, and declarations spell
names the same way. A broken hook also makes an empty test `not ok`; rule 3
rejects that. TODO and SKIP are rejected in the `unit` run too, because a
`t.todo()` placed after an assertion is never reached under sabotage.

**`Judge` fails a test action unless all of these hold.** Observed on Node
22.23.5, each of the first four otherwise exits 0:

| Case | What Node reports | Rule |
|---|---|---|
| a file with no tests | `tests 1, pass 1`, the file's own name | a result that exists only at file level fails |
| only `skip` or `todo` tests | exit 0 | any `# SKIP`, `# TODO` or cancelled test fails |
| `process.exit(0)` in the first test | the file passes; later tests never appear | the reported names must **equal** the declared `tests` |
| no measured file loaded | 100% line and branch | the report must meet §4.3; an empty one fails |
| a plan that does not match | | the TAP plan must be present and match the result count |
| a test prints a look-alike summary | | each summary count (`tests`, `pass`, `fail`, `skipped`, `todo`, `cancelled`) appears **exactly once** after the final plan |

**The rules of the retired `coverage_gate.mjs` belong to `Judge` (P23).** Its
ports (§3.2) let it check, with a fast negative control each on fake ports:

- `src/` holds only directories and regular `.ts` files, no links;
- no `node:coverage` or `@ts-` comment in `src/`, in any letter case;
- `src/index.ts` holds only comments and re-exports;
- the `*.test.ts` files under `tests/` are exactly the declared ones;
- the passing test names equal the declared names, both ways;
- per-file coverage (§4.3).

**The interim gap.** Until slice 2's shadow job is required, lz77's `BUILD` runs
only Node's total 95/95 thresholds. Those do not check each file, and do not
notice a skipped test or `process.exit(0)`. The pull request that removes the
hand-written gate says so.

### 4.3 Coverage (P11)

```text
node --enable-source-maps --experimental-test-coverage
     --test-coverage-lines=95 --test-coverage-branches=95
     --test-coverage-include=dist-unit/src/** --test-coverage-include=src/**/*.ts
     --test-coverage-exclude=../** --test-coverage-exclude=tests/**
     --test-coverage-exclude=dist-unit/tests/**
     --test-reporter=tap --test-reporter-destination=stdout
     --test-reporter=lcov --test-reporter-destination={tmp}/lcov.info
     --test ...
```

`{tmp}` is a placeholder the core replaces with the run's scratch directory, so
the coverage file is outside the staged tree. It is read only if it is a regular
file there; absent or a link gives an empty report, which fails. The include
and exclude patterns are Node's report filters, not Kiln inputs: the files that
**must** appear come from the declared list.

- The two 95s are constants in the plugin. A declaration may raise them, not
  lower them.
- **Both includes are required.** With source maps, Node applies
  `--test-coverage-include` to the compiled path **and** to the source-mapped
  path. Either pattern alone gives an empty report that passes at 100%.
- **`Judge` rejects an empty report.** It reads `lcov`, not the printed table:
  every declared source except the re-export-only `src/index.ts` has exactly
  one record, each at least 95% line and 95% branch. No record, a missing file
  or a duplicate record fails.
- Observed: without `--test-coverage-exclude=../**`, test-bootstrap's own
  sources enter the table and "all files" drops to 28%.
- Observed: a `/* node:coverage disable */` comment hides an untested function
  at unchanged percentages. Any `node:coverage` comment in `src/**` fails.
- Source maps make the report name `src/lz77.ts` rather than compiled output.
- This exact combination of flags has not been run. Slice 1 runs it, with a
  control for each include removed.

### 4.4 What the tracer spike showed

**The KILN04 tracer completes on Node** 22.23.5 and 24.22.3 (Linux amd64,
strace 6.8), after one fix, `-e verbose=!io_uring_setup`, which is a separate
pull request. Without it 12 of 30 `unit` runs were refused as unparsable,
because strace split that call's parameter block across threads. With it, 15 of
15 `build` and 15 of 15 `unit` runs classified cleanly on Node 22, and 8 of 8
of each on Node 24. No file outside §4.1's roots was read for content.

It holds only under three conditions, which the core must meet:

1. **Output directories are created before the action runs.** Otherwise `tsc`
   fails to create a file, makes the directory and retries, and the trace is
   refused as an unstable path.
2. **The classifier's tree is the staged work root**: the inputs, the staged
   `node_modules`, the `uses` outputs and the empty output directories. The
   KILN04 recorder's git tree would refuse every read under `node_modules`, so
   the pilot supplies its own tree.
3. **Run `node …/tsc` and `node --test` directly, never `npm run`.** npm opens
   sockets; `tsc` and `node --test` opened none.

Not traced: test-bootstrap, the `never-pass` preload, and §4.3's include and
`lcov` flags. Slice 1's traced run covers them.

### 4.5 The range judge (issue #22620)

**The gap in §4.3.** Line, branch and function counts are per line or per
block, not per amount of code. A large block that is never taken, written on
one line inside a function that is called, counts as one covered line and costs
one branch. In a file with 20 or more covered branches it passes 95/95.

The range judge closes this. It is part of the same `Judge`, for every
`ts-node-test` action, and it is **only additive**: every rule of §4.2 and
§4.3 stays, and the range rules can add failures but never remove one.

**Input.** The last step (the test run) gets `NODE_V8_COVERAGE` set to a
directory in the run's scratch space. Node 22's runner keeps its own temporary
directory while it works and then moves the raw files there, so one run gives
both `lcov` and the raw coverage (observed on 22.23.5). Each
`coverage-*.json` file is one process's V8 precise block coverage: per script
`url`, a list of functions, each a list of ranges
`{startOffset, endOffset, count}`; the first range is the function.

**Which script, and which offsets.** Tests run the JavaScript that `tsc` wrote
(`node --test dist-unit/tests/*.js`); Node does not transform it. So the ranges
refer to the emitted `.js` file, and offsets are **UTF-16 code units** of that
file's text. The `Judge` requires each entry for a measured script to hold a
range from 0 to exactly that length. The script is matched by its whole path
(the staged work directory plus the output path), never by suffix, so a copy
elsewhere covers nothing.

**Built files are captured before the tests run.** For each declared source
except the barrel, the core reads the emitted `.js` and `.js.map` after the
compile step and before the test step, and hands those bytes to the `Judge`.
If either differs after the test step, the action fails. So a test that
rewrites a map does not change what is judged.

**Intervals.** Within one process, ranges nest: a range's count replaces its
parent's over its own extent. Ranges that overlap without nesting are refused.
A code unit is **executed**, meaning **V8 reports it as executed**, if in at
least one process the innermost range holding it has a non-zero count. That is
not the same as having run: V8 gives no range of its own to some skipped code,
which then takes the enclosing count (see the end of this section). Two ranges with the same extent take the
smaller count. A function is **uncalled** if no process gives its first range a
non-zero count.

**The source map.** There is no earlier map parser to reuse. What slice 1d
validates, and what this rests on, is that only the compiler writes maps
(`"sourceMap": true` in the configuration; no `sourceMappingURL` or
`sourceURL` in any source or test) and that sources are plain text every tool
reads alike (`source-text-encoding`, now applied to the emitted `.js` too). The
`Judge` also requires: version 3; exactly one entry in `sources`, resolving to
the declared source; no `sections`; every position inside its file; and the
`.js` ending with the `sourceMappingURL` of its own map.

**The metric: source positions.** A *position* is a distinct (line, column) of
the TypeScript source that the map names. ("Covered" and "not run" are V8's report,
as above.) A segment covers the generated text
from its column to the next segment's column on the same line, or to the end of
the line. A segment whose text is blank, only `{ } ( ) ; ,`, or a comment
carries no code and is ignored. A position is **covered** only if every code
unit of every segment naming it, white space aside, was executed.

Positions follow the compiler's syntax nodes, not the layout: joining lines,
adding comments or adding types does not change the count. Source bytes were
rejected as the unit, because comments and erased types would dilute an
uncovered block unless the `Judge` lexed TypeScript.

**Code with no mapping counts against the file.** Unexecuted generated text
that no segment covers is never dropped: each white-space separated run of it
that carries code adds one position that is not covered. Comments are not code,
including the inner lines of a block comment that a mapped segment opens.

**Thresholds, per source file.**

| Code | Fails when |
|---|---|
| `range-coverage` | covered positions are under 95% of all positions (integers: `covered*100 < total*95`) |
| `range-uncalled-function` | any function of the script is uncalled |
| `range-not-measured` | the script appears in no process, or the file has code but no position |
| `range-unreadable` | raw coverage, built file or map is absent, malformed, inconsistent or over a limit |
| `built-file-changed` | a captured file differs after the test step (the core's rule) |

95% is P11's number and, like the other two floors, a constant in the plugin.
The barrel stays exempt because it may hold only re-exports.

**Bounds (CWE-400).** Each is an error, never a truncation:

| What | Limit |
|---|---|
| raw coverage files; bytes, all together | 256; 64 MiB |
| scripts; functions; ranges, all files together | 100,000; 1,000,000; 2,000,000 |
| one built `.js` or map | 4 MiB |
| nesting inside a raw coverage value that is not read | 64 deep |
| map segments, one file | 500,000 |

The interval work sorts the ranges and sweeps them once per function list, so
it is `O(n log n)` and never `ranges × file length`. The directory is read
without following links, and anything in it that is not a regular `.json` file
is refused.  Raw coverage is decoded token by token, so a limit applies before
what it limits is held in memory, and as strictly as configurations are: a key
is spelled exactly, appears once, and is one the runtime writes.

**Trust.** The raw coverage directory is written by the processes under test,
so it has exactly the standing of the `lcov` file, which Node derives from the
same directory: ordinary code cannot shape it, and hostile test code can. It
may forge a coverage file, or rewrite the script before loading it. That is the
run-time forgery limit of §5.4, unchanged, until the tracer and sandbox slices.
Because the range rules are additive, a forgery can at worst bring the verdict
back to what §4.3 alone would give.

**What it still does not show.**

*Skipped code that V8 reports as executed.* V8 block coverage counts at certain
constructs only (conditionals, loops, `switch`, `try`, `return`, `throw`,
`await`, `yield`, `&&`, `||`, `??`, `?:`, optional chaining). Where skipped
code has no counter, it inherits the enclosing count and reads as covered. The
amount is **not bounded** by the 95% threshold or by anything else: a whole
function body can read as covered. Observed on Node 22.23.5 with `tsc` ES2022
output, each pinned by the `gaps` fixture:

| Skipped, and reported as executed | Example |
|---|---|
| the rest of a block after a call (or any expression) that throws, also inside `try` | `boom(); a(); b();` |
| the right side of `??=`, `\|\|=`, `&&=` when not needed | `c.v ??= [a(), b()]` |
| a parameter default when the argument is supplied | `f(x = a() + b())` |
| a destructuring default when the value is there | `const { x = a() } = o` |
| the arguments after one that throws | `g(boom(), a())` |
| the update of a loop that always leaves from its body | `for (;; i += a()) { return i; }` |
| the update of a loop whose body never runs | `for (let i = 0; i < 0; i += a()) {}` |
| the condition of a `do`-`while` that the body always leaves | `do { return 1 } while (a())` |

The fixtures hold what one runtime version reported, and each records it
(`node-version`). A test compares that with the plugin's pin, so moving the pin
fails until `testdata/range/generate.sh` has been run with the new version.
The blind spots are therefore looked at again on every pin change, not on their
own.

The list is what was looked for and found, not a proof that there is nothing
else. Code after an `if` or a loop that an exception leaves, code after
`yield` or an `await` that does not return, and optional-call arguments are
reported correctly.

No mode of the runtime closes this: the runner and `NODE_V8_COVERAGE` already
collect block-granularity ("detailed") coverage, which is where these ranges
come from. A rewrite of the compiled output before the run could make most of
it observable: an empty block `{}` after each expression statement gets a
continuation count of 0 when the statement threw (observed, also with
`if (0);`); `a ??= e` written as `a ?? (a = e)` counts its right side
(observed for `||`); a default written as `if (a === undefined) a = e` counts
it. That changes what runs, needs the maps rewritten with it, and does not help
with a throw inside one expression, so it is not done here. The **tracer slice**
is where execution is to be observed independently of these counters.

*Other limits.* Positions are a proxy for amount of code: one long literal is
one position. Code under 5% of a file can stay unexecuted, and covered code
added to a file raises the share. As in §5.4, the gate finds code that was not
run, not tests that assert too little.

## 5. Who judges a pull request (P13)

A pull request's content never judges itself.

### 5.1 The judge is built from base

For every skip and record decision, these are built from the **base commit**
(the first parent of the tested merge commit), never from the pull-request
head: the Kiln engine, the npm plugin, the validator of §8, `Judge`, the
tracer and the gate script.

**Our test tooling is part of the judge (P18).** `test-bootstrap`, `pbt` and
`fuzz` are built from base too, and lz77's tests run against those builds. A
change to lz77 that needs a new matcher or generator is therefore two pull
requests: the tool first.

**Gate paths** are:

- `code/programs/go/kiln/**`, `code/packages/go/kiln-plugin/**`,
  `code/kiln/**`;
- every in-repo Go module in Kiln's module graph, **derived from its `go.mod`**
  at run time, not from a hand list. Today that is `code/packages/go/`
  `action-key`, `diagnostics`, `grammar-tools`, `lexer`, `parser`,
  `directed-graph`, `state-machine`, `strace-lexer`, `strace-parser`;
- `code/packages/typescript/{test-bootstrap,pbt,fuzz}/**` and the
  `tsconfig.base.json` they extend;
- `code/specs/contracts/host-*/`,
  `code/packages/{typescript,go}/host-*/`, VER38's drift check and scan
  scripts, and `code/packages/typescript/test-bootstrap-cli/**`;
- `.github/**`.

**A pull request that changes a gate path** skips nothing and may not add
records. Everything runs, on all three systems, including the engine's own
tests (built from head, as tests of the change). Rule 1 freshness (§7.2) is
not enforced on it, since it may not add the records; the rewrite rule still
is. Its changes start judging once they are on base.

So records enter only through pull requests that leave the judge alone. After
an engine change every action is unrecorded and runs until such a pull request
records it.

**A package's contract is read from both trees.** The contract is neither the
package's nor the judge's: a pull request may change it, and it decides what
the tests must show. So it is the one input outside both that a judged package
may declare, under these terms:

- The path is `code/specs/contracts/<pkg>/<pkg>.warrant`, where `<pkg>` is the
  package directory's name, spelled exactly in the declaration
  (`../../../specs/contracts/<pkg>/<pkg>.warrant`). No pattern, no directory,
  no other file under `contracts/`. It is an input only, never an output, and
  not of a `dep:` action.
- It must be tracked at that path and open as a regular file through the reader
  every other input uses, which refuses a link. A link standing for one of its
  directories is tracked under the link's name, so the path is not (CWE-59).
- The rule applies when base's declarations or head's name it. The gate reads
  **base's copy and head's copy**, and the head's declared tests must stand for
  the union: each `example` of either copy has a `warrant example <name>` test
  in `unit`, and each `claim` a `warrant claim <name>` test in `property`.
  Base's copy stops a change from weakening its own contract (dropping a block,
  its test, or the declaration itself). Head's copy stops a contract change from
  landing without tests that meet it. A contract that is new at head has no
  base copy.
- The contract is read as lines of text for block names; nothing in it runs.
  The failures are `contract-unreadable` and `contract-untested`, in fixed
  text that carries nothing from the file.

**Removing a block takes two changes (D-KILN22-retired).** The union above is
the required side only. The run-time name check (§10.4) accepts a test that the
head's copy names, or whose declared name the head's marker lists in
`retired_tests` (§8.2). Retiring a name requires nothing and excuses no block
that either copy still states.

1. One change removes the block and lists its test's declared name in
   `retired_tests`. Base's copy still requires the test, which stays.
2. A later change removes the test (with `removed_tests`) and the entry.
   Neither copy asks for it.

Between the two, the entry keeps the leftover test accepted, so other changes
pass. A rename is the new block with its test, then the two steps for the old
one. Step 1 without the entry is refused (`warrant-names`), and one change doing
both steps is refused by base's copy (`contract-untested`). An entry whose test
is already gone is allowed; the gate reports it as `INFO stale-entry`.

A marker is under `code/kiln/`, a gate path, so both changes are engine changes
in the sense above.

### 5.2 The engine digest

Every action digest includes `engine`: the SHA-256 over the sorted
`(path, content hash)` list of the engine sources (Kiln, the plugin SDK and
plugin, the Go modules above, `test-bootstrap`, `pbt`, `fuzz`, the host
contracts and their mirrors, the gate script and the pilot's workflow file),
plus the pinned Go version. From [KILN23](KILN23-engine-evidence-records.md)
step E3 the list also holds `typescript/kiln-evidence` (its preload included)
and the D-7 scan with its allowlist. Markdown and changelogs are left out. An
engine change therefore invalidates every earlier record.

A **revert to an old state** would otherwise skip on a historical verdict: its
digest has a record on base from long ago. Two rules limit this. §6 skips an
action only when its digest equals base's **current** digest, so a change that
reverts always runs; and the engine digest stops a record made by a different
judge from matching at all.

### 5.3 How the job runs

- `npm ci --ignore-scripts` everywhere.
- Permissions stay `contents: read`, and checkout uses
  `persist-credentials: false`. The "CI gate" job also needs `checks: read`
  once it reads the guard's result (§5.5).
- The judge is built and its decisions (digests, skips) are computed before
  any head code runs.
- Staged bytes are hashed before and after each action (§4).
- No step of this relies on CODEOWNERS or human review.

### 5.4 What is still undefended

Say this plainly, because every pull request self-merges:

- **The workflow on `main` is trusted.** §5.5 stops a pull request from
  rewriting the workflow that judges it. It does not stop an earlier,
  self-merged pull request from having weakened the workflow or the guard on
  `main`. No required check can protect the branch that defines it when
  nothing but checks approves a change.
- **The "CI gate" job lives in `ci.yml`** (P20). A pull request can edit that
  job so that it no longer reads the guard of §5.5, and then merge.
- **Until §5.5 is in place** (slices 1-5), a pull request can edit `ci.yml`
  and remove the base-build step, the job or the gate. Nothing is skipped in
  that period, but a check can be silently lost.
- **Head code runs on the judge's machine.** On Linux the tracer rejects writes
  outside an action's outputs. On macOS and Windows nothing stops a test from
  altering the judge binary or the report in the same job.
- **Tests can be weakened in place.** A pull request can keep every name and
  assert less. The sabotage run finds tests that assert nothing, not tests that
  assert too little.
- **A hostile test can forge a sabotage marker** by printing a look-alike line.
  The markers catch mistakes.
- **A hostile test can forge coverage at run time** (`eval` or `vm` with an
  assembled `sourceURL`, an assembled loader name, or writing into the raw
  coverage directory of §4.5).

### 5.5 A check outside the pull request (P17, P20)

GitHub runs a `pull_request` workflow from the merge commit, so the workflow
that calls the base-built judge is head content. **Before slice 6 enables any
skip or record, the guard below is on `main` and the existing required "CI gate"
reads it.** No repository setting changes.

The guard is a `pull_request_target` job, `kiln-pilot-guard`. It is defined and
run from the base branch, **never checks out or runs pull request code**, reads
head files only as data, holds `contents: read` and no secrets. It fails if:

- the pull request changes anything under `.github/**` **and** also changes a
  pilot package's inputs or adds a record or revocation (split it in two);
- the head's calling job breaks rule 6 of §8.2;
- any head workflow declares another job named `kiln-pilot-guard`.

"CI gate" fails unless the guard's run from that base-branch workflow succeeded
for the head commit; missing or unfinished is failure. That a
`pull_request_target` result can be read this way has not been verified; slice 6
verifies it on the real repository first.

**Residual risk, accepted (P20):** a pull request can edit the gate job in
`ci.yml` itself. The guard then reports a failure that nothing requires.

## 6. When an action may be skipped (P3, P6)

```text
skip(a)  =  event is pull_request
        and no ci-full-build label
        and host is Linux amd64 and the tracer's self-test passed in this job
        and the diff touches no gate path
        and the guard of §5.5 is on base and read by "CI gate"
        and digest_head(a) == digest_base(a)
        and pilot/run-<digest_head(a)>.json exists on base
        and digest_head(a) is not revoked at the current base tip
        and no action that will run uses a
```

- `digest_base` is computed from base's tree and base's declarations. An action
  that base does not declare is never skipped.
- **A running action forces its `uses` to run**, transitively, because their
  outputs are needed and nothing stores them.
- Everything else runs: pushes to `main` (already a forced full build,
  `ci.yml:47`), scheduled runs, dispatches, macOS, Windows, and any run where
  the log cannot be read. The daily full build reruns everything and never
  skips.

## 7. The change record (P4)

### 7.1 Format

The log is `code/packages/typescript/lz77/CHANGELOG.d/`, committed with the
package. It gains a `_meta.md` and these files. `CHANGELOG.md` stays.

| File | Schema | Meaning |
|---|---|---|
| `kiln-<sha256>.json` | `kiln-change/1` | file and action declarations, and file tombstones (§3.4) |
| `pilot/run-<digest>.json` | `kiln-run/1` | the complete state of one action |
| `pilot/revoke-<sha256>.json` | `kiln-revoke/1` | a digest that must no longer cause a skip, and why |

A run record holds `package`, `action`, the action definition (`rule`,
`rule_version`, argv, env, input paths, outputs, expected test names),
`engine` (§5.2), the tool pins, `files` (path to SHA-256 of the staged bytes,
or `null` for a declared-absent path) and `uses` (action name to **that
action's digest**). The file is canonical JSON with no timestamp, host or
author, and **its name is the SHA-256 of its bytes**: that is `digest(a)`.

The argv is recorded **unexpanded**: a value that differs between machines is a
placeholder. From [KILN23](KILN23-engine-evidence-records.md) §3.2 that
includes the preloads' absolute `file:` URLs, recorded as
`<kiln-evidence-preload>` and `<never-pass-preload>`, so that a digest matches
across machines.

Because `uses` carries digests, a change anywhere below an action changes its
digest: `tsconfig.json` changes `build`, which changes `integration`; a
dependency's source changes its `dep:` action, which changes every user.
Fetch actions contribute their inputs' hashes to their users' records.

Records are states, not deltas, so they have no predecessor chain, cannot fork
and are matched by set membership.

### 7.2 The trust rule (confirmed, P6)

Head is the tree CI tests (the merge commit of a pull request); base is its
first parent.

1. **Freshness, on `pull_request` only.** For each action, if
   `digest_head ≠ digest_base`, the head log must contain
   `pilot/run-<digest_head>.json`, or the build fails `KILN_RECORD_STALE`.
2. **No unproven record.** A pull request that adds a record for digest D
   fails unless D is the `digest_head` of some action **and that action ran
   traced on Linux amd64, and passed, in the same gate**
   (`KILN_RECORD_UNPROVEN`). On such a pull request, "tracer unavailable" is a
   failure, not a fallback.
3. **Nothing rewritten.** No declaration shard, run record or revocation
   present on base may be edited or deleted (`KILN_RECORD_REWRITTEN`).
4. **The skip decision** compares the head's hashes with the log **as it is on
   base** (§6). The pull request's own records never cause a skip.
   Revocations are read from the **current tip of the base branch**, fetched at
   gate time, not from an older merge base; the pull request's own revocations
   also count, since they can only cause runs.

On `push` and `schedule` everything runs. A missing record is listed in the
report and does **not** fail: after two pull requests merge in parallel, the
combined state can have no record, and failing `main` for that would turn it
red for a state nothing is wrong with.

Why equal hashes mean "tested": a record reached base through a pull request
whose base-built gate computed the same digest and ran it traced and green
(rule 2). The record states **which files were in the state**; the gate, not
the record, states that it passed.

### 7.3 Writing a record

```console
kiln pilot record typescript/lz77    # Linux amd64 only
kiln pilot check  typescript/lz77    # rules 1 and 3, as CI runs them
```

People never write or hash a record. `record` writes one for every action
whose current state has none, and deletes records that are absent from base
and match no current action (left over from earlier commits of the branch). It
refuses to run on macOS or Windows. It runs no tests and proves nothing by
itself; rule 2 is the proof.

A developer on macOS or Windows takes the records from the pull request's
Linux job, which uploads the records it expected as an artifact when it fails
`KILN_RECORD_STALE`. They hold paths and hashes only.

### 7.4 Parallel pull requests

Each record is its own file named by its content, so two branches never edit
the same file.

```text
base: src=S0 test=T0        PR A: src=S1 test=T0   records unit(S1,T0)
                            PR B: src=S0 test=T1   records unit(S0,T1)
main after both: (S1,T1)    no record matches, so unit RUNS
```

If B's checks run after A merges, rule 1 fails B as stale and B re-records. If
both merge on older checks, the push to `main` runs the combined state and
passes, listing the missing record. CI cannot commit it (`contents: read`), so
**every later pull request runs that action** until one of them adds the
record; `record` does this without being asked, and rule 2 accepts it because
the action ran there. A missing record only costs time.

### 7.5 What the log cannot say

| Situation | Effect |
|---|---|
| First adoption, or no record for a state | the action runs |
| A state made by combining merges | runs (§7.4) |
| `main`'s run was cancelled or never started | pull requests may skip on the merged record; its pull-request gate had run it |
| **A flaky pass** | the record is on base and wrongly allows skips. This is the residual risk (P8). The daily full build reruns everything; when it turns red, `kiln pilot revoke <digest>` adds a revocation, which self-merges like any change |

### 7.6 Tombstones and compaction

- Declarations use KILN07 `null` tombstones and KILN12 compaction as written. A
  compaction keeps every `@file:` tombstone (§3.4).
- A run record is never tombstoned. A revocation withdraws a digest.
- **The pilot deletes nothing from base.** KILN07 (line 69) leaves history
  deletion to a later spec. That spec may drop records whose digests are not
  current; losing one costs a re-run. It must never drop a revocation while the
  record it revokes can still be restored.
- Growth is one small file per changed action per pull request: acceptable for
  a pilot, not for the repository (§14, Q4).

### 7.7 Toolchain and lockfile

The tool pins and every lockfile are part of each digest. The runner image is
not, because a developer's machine cannot compute it (§14, Q5).

## 8. Ownership: who builds the package

### 8.1 States

[KILN18](KILN18-hermetic-verified-roadmap.md) §9.1:

| State | `BUILD` | Who decides | Comparison |
|---|---|---|---|
| legacy | present | Go build tool. No marker | none |
| shadow | present | Go build tool; Kiln also runs | every run |
| native | present | Kiln; `BUILD` still runs beside it | every run |
| retired | **absent** | Kiln only | none |

A difference found in shadow or native is a **finding, not a build failure**
(KILN18 §9.1): it is listed in the report and blocks the next state move until
resolved. In native, a red Kiln result still fails the build.

**Before 5b, 20 consecutive clean comparisons on each host, spanning at least
7 days**, counted from runs on `main` (push and schedule), where nothing is
skipped. Four schedules a day reach 20 in about five days on Linux and Windows;
macOS runs once a day (§9.1), so it reaches 20 in about twenty. The seven-day
floor is so that at least one runner image update is likely to fall inside. A
separate job, `kiln-pilot-history`, runs only on a state-change pull request,
executes no head code, holds `actions: read`, reads those runs' reports and
fails if they are not all clean.

Every state change a pull request makes is printed in the job summary.
§11, "Slice 5b, the history check", says exactly what is counted.

### 8.2 The marker

`code/kiln/owners/typescript/lz77.json`, one file per package, so two
migrations never conflict:

```json
{"schema":"kiln-owner/1","package":"typescript/lz77","state":"shadow",
 "required_actions":["install","dep:test-bootstrap","build","unit","sabotage"],
 "removed_actions":[]}
```

A marker may also hold `retired_tests`, a list of at most 512 distinct declared
test names, each at most 512 characters with no line break. It is optional, read
from the tree under test, and only ever accepts a test (§5.1). It may also hold
`evidence_floors` (§11, slice 4b), which only ever asks for more. Anything else in
the field fails as an invalid marker, in fixed text.

Rules, checked by `kiln pilot validate`, **built from base**, on every pull
request:

1. The marker is read from base and head. No CODEOWNERS entry is relied on.
2. The packages Kiln must run are the **union** of markers on both, and their
   actions the union of `required_actions`. A pull request cannot add a marker
   its own gate does not run, or drop one silently.
3. States move one step per pull request. Removing a marker is its own change,
   and is refused for a package with a `property` or `fuzz` action (rule 12).
   A move to `retired` is refused (`retire-unproven`) unless the history check
   of §8.1 will judge the same change: head's `ci.yml` wires it (rule 6). A
   move to `retired` that also changes `.github/**` is refused
   (`retire-with-workflow-change`).
4. `retired` with a `BUILD*` file fails. Any other state without one fails.
5. A marker naming a directory with no `package.json`, or a package with no
   replayable declarations, fails as stale.
6. While any marker exists, `ci.yml` must define the `kiln-pilot` job, list it
   in `ci-gate`'s `needs`, give it no `if:`, and require its result to be
   exactly `success`. The same holds for the history job, whose whole text is
   fixed (§11, slice 5b).

And it reads **base's declarations** as well as head's:

7. Every declared `tests/**/*.test.ts` is an input of a test action. A new test
   file that is not declared fails `undeclared-file` (§3.6), and one declared but
   not wired in fails here.
8. Each required action keeps its base `rule` kind and every base test name,
   unless the head declaration lists the name in `removed_tests` with a reason.
   The marker's `removed_actions` lets an action go, but not its test names:
   each is still listed, in any head action's `removed_tests` (slice 4b). Both
   lists are in the diff and in the job summary.
9. Where base or head declares the package's contract, every block of base's
   copy and of head's has a declared test (§5.1). `removed_tests` does not
   excuse one. Head's copy states every error code base's does (slice 4b).
10. No evidence floor of base's marker is lower or gone in head's, and a marker
    that has one is not removed.
11. An action that carries floors (`property`, `fuzz`) is not removed or given
    another rule, `property` has no fewer tests and `fuzz` no fewer targets than
    at base, whatever `removed_tests` says. No base `property` test name is in
    another action at head, and no base fuzz target is in another action, or in
    `fuzz` without its `fuzz target ` prefix (slice 4b, §8.2).
12. The marker of a package that has a `property` or `fuzz` action at base is
    not removed (slice 4b).

`code/BUILD-EXEMPTIONS` is **not** used. An `EXCLUDED` or `PENDING` line
silences the check; a marker moves it to another gate.

### 8.3 What else knows about BUILD files

| Place | Today | Change at the flip |
|---|---|---|
| `build-tool/internal/validator/package_roots.go:345`, called at `main.go:2140` | a source-bearing root with no `BUILD` is an orphan | accept a root only when its marker is `retired` |
| `code/scripts/npm_lockfiles.py:258-268` | the "lockfile missing" check covers directories whose `BUILD` runs `npm ci` | add marked packages to that set |
| `.github/workflows/publish.yml:345-354` | a TypeScript release reads and runs `BUILD` | a release of a `retired` package is **refused** with a message, until a follow-up makes publish run Kiln with no skipping |
| `code/scripts/portfolio_stats.py:175` | counts files named `BUILD` | no code change; the figure drops by one |
| build tool change detection | maps changed paths to packages | slice 5 must show that a change under lz77 neither rebuilds everything nor goes unnoticed |
| `code/specs/data/ci-package-durations.json` | has a `typescript/lz77` entry | removed |

**A gap: the build tool sees no edges for the plugin.** `code/kiln/plugins/npm`
is outside `code/packages` and `code/programs`, so the Go build tool discovers
its `BUILD` but gives it the language `unknown` and no dependency edges. A
change to Kiln or to `kiln-plugin` therefore does not rebuild it, and a change
to it does not rebuild Kiln through the graph. Slice 1's plugin `BUILD` runs
Kiln's pilot tests itself to cover the second direction. The first is not
covered: an engine change that breaks only the plugin's own tests is caught by
`kiln-pilot` only as far as lz77 exercises it. Slice 2's engine-test run (§5.1)
must name the plugin's tests explicitly.

## 9. The CI job

`kiln-pilot` in `ci.yml`:

- no `if:`, matrix `ubuntu-latest` and `windows-2025` on every run, plus
  `macos-latest` on the daily cross-OS run and on a dispatch that asks for it
  (§9.1), the labels the build matrix uses (`ci.yml:585-587`);
- in `ci-gate`'s `needs` (`ci.yml:7611`);
- **not** added to the roll-up loop that accepts `success|skipped`
  (`ci.yml:7761`). It has its own case accepting only `success`.

It writes a `kiln-pilot-report/1` and fails unless: at least one package was
planned; the file rules of §3.6 passed; every required action is listed as `passed` or `skipped` (with the
matching record digest); and every `passed` test action met §4.2. A missing,
unknown or `not-run` status fails. **`skipped` is rejected** unless the host
is Linux, the event is `pull_request` and the tracer's self-test passed.

Per [VER00](VER00-verified-shipping-program.md) §7.3 (line 535), `property` and
`fuzz` print only the action, the test name and a closed failure ID. Their
captured output, assertion messages and counterexamples are not forwarded:
assertion errors carry the actual and expected values (CWE-209). Reproduction
is local, from the fixed seed.

**Comparison** (shadow and native) runs the `BUILD` lines and Kiln in the same
job, so it does not depend on change detection selecting lz77. It compares:
overall result, test names with each pass or fail, line and branch coverage,
and the digests of `dist/`.

### 9.1 Slice 2 as built

**The files.** `ci.yml` has the `kiln-pilot` job, which only calls the reusable
workflow `.github/workflows/kiln-pilot.yml`. The gate script is Kiln itself:
`kiln pilot validate` (§8.2) and `kiln pilot gate` (validate, run, compare,
report).

**The macOS leg.** `kiln-pilot` `needs: detect` for one value,
`cross_os_full`, which adds `macos-latest` to the matrix. It still has no
`if:`. If `detect` fails the job is skipped, and `skipped` fails "CI gate".
The calling job's text is fixed: rule 6 of §8.2 compares it, comments and
blank lines aside, with the forms the base validator knows. So changing it
takes two pull requests, the validator first.

**The judge is built from base (P13, P18).**

1. The head is checked out in `head/` with two commits. The base commit is
   `HEAD^1`, on every event: for a pull request's merge commit, the target
   branch. On a push the job assumes a squash or merge commit, and fails
   unless `github.event.before` is `HEAD^1`: a push of several commits would
   otherwise let one of them build the judge. It fails closed, a new branch's
   all-zero `before` included.
2. The base commit is checked out again in `base/`, and Kiln is built there,
   with `GOWORK=off`, no build cache and `-buildvcs=true`.
3. The gate refuses to judge unless the commit stamped into its own binary and
   the commit of `base/` both equal the head's first parent.
4. The test tooling is read from `base/`, not from the head: the pack names the
   repository paths that belong to the judge, and the gate serves those from
   the base tree when it runs the actions. So that the tooling used is the one
   at those paths, the validator also refuses a head path that is another
   spelling of one (`judge-path-alias`: letter case, trailing dots or spaces,
   a `~` beside a judge path, and any such spelling of a marked package's
   contract path), a declared input or output outside both the
   package and the judge (`input-outside-judge`; the package's own contract is
   the one input let in, and §5.1 holds it to both trees), a directory dependency
   outside the judge (`dependency-outside-judge`) and a base directory
   dependency that head no longer takes from the same place
   (`dependency-replaced`). The package is still head's, its tests included: a
   test may import whatever the package itself holds, and Unicode spellings
   a file system equates by other rules than case folding are not caught.

So an edit at head to Kiln, to the plugin or to test-bootstrap does not take
part in the verdict. The workflow file itself is still head content until the
guard of §5.5 is on `main` (slice 6, P17); §5.4 says what that leaves open.

**One-time bootstrap.** In the pull request that adds the gate, base has no
gate to build. The workflow then builds from the head and passes
`--bootstrap`; the job summary says so. The condition is read from the base
tree alone (`base/code/programs/go/kiln/pilotgatecmd.go` is absent), a
base-built gate refuses the flag, and the validator refuses a pull request
that removes the gate's source or workflow. With an unmodified workflow it
cannot happen again; until slice 6 the workflow is head content.

**Order, and what head code can do.** The validator runs no head code. The
declared actions then run head's tests through the runtime; §5.4's Linux tracer
does not apply in this slice, so nothing observes or confines them. The `BUILD`
lines run last. Kiln's verdicts are values in the gate's memory before the
first of them, and the exit code follows from those. Head code runs as the same
user with no sandbox, so that is all that holds: it can change files, the
checkouts and the runner's command files among them. The command files and
tokens are left out of the `BUILD` lines' environment, which prevents
accidents and not a line that looks for them, and a hosted runner's
passwordless `sudo` reaches the gate process itself.

**The job summary** is replaced, not appended to, after the last `BUILD` line,
so that nothing written there before can hide or forge the gate's text. A
process that outlives the gate can still write to it afterwards: nothing kills
a command's children on Windows yet, and `setsid` leaves the group on Unix.

**The comparison.** For each package in `shadow` or `native` the gate runs the
host's `BUILD` lines and compares: whether everything passed; each test name
with pass or fail; line and branch coverage of every file Kiln measured; and
the bytes of every file a compile action declares. The pack supplies the
environment that makes the `BUILD`'s test runner also write its report to
files, and reads them. Anything that differs or cannot be read is a finding.
A finding fails the job only in a pull request that moves a state above
`shadow` ("blocks 5a"). A red Kiln result always fails it.

**Removing a marker is its own change** (§8.2 rule 3): only from `shadow`, and
the pull request changes no file of that package.

**Engine tests (§5.1).** When a pull request changes a gate path, each leg also
runs, from the head, the tests of `kiln-plugin`, of the npm plugin by name, and
Kiln's pilot tests. Gate paths are read from Kiln's `go.mod` in both trees,
with the fixed directories of §5.1.

**Known gap: reading what a `BUILD` line left, on Windows (CWE-367, CWE-59).**
The gate looks at a report file, opens it and looks at the handle again. On
Linux and macOS the open also refuses a link (`O_NOFOLLOW`) and does not block
on a pipe (`O_NONBLOCK`). On Windows both flags are zero, so a process that
outlived its `BUILD` line can swap the file for a link between the look and the
open, and the gate reads the link's target if it is a regular file of a
bounded size. It is read as a test report and nothing more; the race is not
closed.

**Out of scope for the staged pilot: a manifest above the package (CWE-427).**
A `package.json` in a parent directory with `workspaces` that match the package
makes it a workspace member: the package manager then takes that root's
`overrides` and lockfile, and a member whose name matches a dependency is
linked in its place. The pack reads only the manifests and lockfiles of the
package and its siblings. That is enough for Kiln's own run, which installs in
a fresh directory holding the declared inputs alone, and the repository has no
such parent manifest today. It does not cover a `BUILD` line run in a checkout,
and the pack must examine parents before an install ever runs in one. Also out
of scope: the install check holds the direct `file:` dependencies of a
manifest, not those of its siblings' manifests, which come from the base tree.

**Required actions today.** The `sabotage` action of §3.5 is not wired yet: the
preload is in test-bootstrap, but no rule of the plugin runs it. lz77's marker
lists the actions that exist. Wiring it, and adding it to the marker, is owed
from slice 1.

## 10. lz77 climbs the VER ladder (P5)

### 10.1 Gaps against VER00 §3

VER00 (line 116): a rung is live for a language only when its lane exists and
passes conformance, and which rungs are live is policy read from a protected
ref. **This spec declares no rung live.** The pilot records "evidence ran and
passed"; a ship report still says `not-live` for any rung policy has not
switched on.

| Rung | lz77 today | Missing | Provided by | Pilot status |
|---|---|---|---|---|
| E0 audit | a CHANGELOG note on CWE-789 and hostile-header tests; no `required_capabilities.json` | manifest with no capabilities; analyzer run; one row per class of registry v2 | [VER15](VER15-weakness-registry.md), [VER15a](VER15a-weakness-registry-v2-and-lane-matrices.md), `ca-capability-analyzer` | evidence run; many rows stay `open` |
| E1 unit | two test files, 80% line gate | 95% line and branch; rejection cases; the Warrant file's examples | [VER04g](VER04g-typescript-warrant-compiler.md), `test-bootstrap` | run |
| E2 integration | none | tests through the built public export. lz77 has no host capability, so there is no real service to integrate with | `test-bootstrap` | run; whether this satisfies E2 is Q6 |
| E3 property | a seeded sample, no shrinking | properties with shrinking and replay; the Warrant file's claims | [VER05a](VER05a-typescript-pbt-engine.md), `typescript/pbt` | run |
| E4 fuzz | none | campaigns over `decompress` and `decode` | [VER06b](VER06b-typescript-fuzz-engine.md), `typescript/fuzz` | run, **with hand-placed coverage edges**, not source coverage |
| E5 proof | none | a proof for all inputs | needs a TypeScript front end to the Warrant IR; [VER09a](VER09a-typescript-sat-solver.md) gives a SAT solver only | **`not-live`**, issue #22588 |
| E5 bounds | none | output, step and memory budgets in code, then proofs | budgets: slice 3. Proofs: issue #22588 | budgets tested; proof **`not-live`** |
| E6 native/UI | no user interface | | | not applicable |
| Microbenchmarks | none | a benchmark with deterministic counts | [VER07f](VER07f-typescript-microbenchmarks.md), `microbenchmark`, `rank-statistics` | run; timings reported, never gating |

### 10.2 What is wrong with lz77 today

Observed on 2026-12-23:

| # | Observation | Cause (`src/lz77.ts`) | Class |
|---|---|---|---|
| F1 | `compress` with `maxMatch` above 255 returns bytes that decompress to **shorter data, silently** | `setUint8` / `setUint16` truncate (233-235) | CWE-704 |
| F2 | a crafted input of about 4 MiB makes `decompress` die with an uncaught `RangeError` | no output budget; output built as `number[]` (188) | CWE-400, CWE-409 |
| F3 | `decode` accepts fractional or `NaN` offsets and emits zeros; `nextChar` 300 becomes 44 | only `0` and too-large are tested (196) | CWE-20, CWE-704 |
| F4 | a truncated stream returns partial data with no error; a bad offset stops silently | count clamped (257), short header returns empty (250), `break` (196) | CWE-20 |
| F5 | the package's `main` is `src/index.ts`, so a consumer gets TypeScript source, not `dist/` | `package.json` | |

F4 is today's intended behaviour and is asserted by
`tests/hostile_headers.test.ts:44-60`; P7, P15 and P16 change it. The README
also still describes `vitest`.

### 10.3 Hardening (slice 3)

The behaviour goes into CMP00 first, as slice 3's first commit or a spec pull
request before it. CMP00's invariants (line 457) describe encoder output, not
hostile input.

- A typed `Lz77Error` with a closed code and a fixed message per code. No
  message contains input bytes or values. `OFFSET_OUT_OF_RANGE` is the owner's
  name (P15); the other names (truncated, trailing bytes, bad token, bad
  parameter, output budget, input budget) are fixed by the Warrant file.
- Truncation at any byte, a count larger than the tokens present, and bytes
  after the last declared token are errors (P7, P16). An offset of 0 with a
  length, before the start of output, or above 4096 is `OFFSET_OUT_OF_RANGE`,
  and so is a literal (length 0) with a non-zero offset (P21).
  There is one decoder and no lenient mode.
- `windowSize` is an integer 1..4096 (an encoder that could emit a larger
  offset would write streams the decoder refuses), `maxMatch` 0..255,
  `minMatch` 1..255. Every token field must be an integer in range.
- Limits: `maxOutputBytes` (default 64 MiB, covering seed plus output),
  `maxTokens` (default 4,194,304) and `maxInputBytes` for `encode` and
  `compress` (default 4 MiB). `deserialiseTokens` checks the token count
  against `maxTokens` **before** allocating any token object; `maxOutputBytes`
  alone would act too late. The defaults keep every default round trip legal,
  since each token consumes at least one input byte.
- Decoding is two passes: validate and size, then allocate **one**
  `Uint8Array` of exactly that size.
- Two seams make the bounds testable, exported from `src/lz77.ts` and not from
  the index: `decodedSize(lengths, seedLength, max)`, a pure function over an
  iterable of numbers, and a decoder that receives its allocator.

### 10.4 The Warrant file

`code/specs/contracts/lz77/lz77.warrant` (P14) is the language-neutral
statement of lz77's behaviour. It is written separately; this pilot consumes
it. It feeds E1 (examples), E3 (claims), E4 (the error set the fuzzer must
reach) and E5 (the bounds to be proved later). The release gate and Warrant
spec scans learn the `contracts/` path as separate work.

**Acceptance.** Every `example` runs as a `unit` test named
`warrant example <name>`, and every `claim` as a `property` test named
`warrant claim <name>`. The file is an input of both actions, read by the gate
from base and head as §5.1 says, and the gate
fails if its set of names differs from the set that ran. Negative controls: an
example added without a test fails; an implementation change that breaks one
example fails `unit`. If the TypeScript Warrant compiler cannot express the
file (§14, Q7), the bodies are hand-written and reported as such; the name
check then shows that each has a test, not that the test says the same thing.

### 10.5 CWE matrix

Status words follow VER15a: **excluded** (cannot happen, mechanically
checked), **discharged** (every item of the registry's `required_evidence`
supplied), **open** (anything else). "Tested" is evidence, not discharge.
**Exempted** is an explicit, listed exemption on an open row (P9), ending when
issue #22588 delivers the proof tooling; it is never reported as passed.

Each test names a **negative control**: the bug is planted in a copy of the
source and the named action must fail.

| Class | (a) By construction | (b) Proved | (c) Tested, and the planted bug | (d) Residual | Row |
|---|---|---|---|---|---|
| CWE-409 decompression bomb | a 4-byte token yields at most 256 bytes, so output is at most 64× input, *given `length` comes from one byte* | none | the injected allocator is **never called** for a refused input; property: output ≤ budget. Plant: allocate before the check | a caller may raise the budget; memory is still linear in it | **open, tested, exempted** |
| CWE-400 resource exhaustion | decode loops are bounded by token count and the budget | none | counted copy steps ≤ tokens + output; encode comparisons ≤ `windowSize × n × minMatch`; limits refuse before allocation. Plant: rescan the window per output byte, through the counter | **the counter is blind to work that does not increment it**; the encode bound is an argument plus a test. At `windowSize` 4096 and `minMatch` 255 it is large: callers must not take these from untrusted input | **open, tested, exempted** |
| CWE-835 infinite loop (lane threat) | every decode loop counts up to a validated integer | none | `offset < length` overlaps; `Infinity`, `NaN` refused. Plant: remove the integer check on `length` | engine defects | tested |
| CWE-125 out-of-bounds read | no native code; assumes V8 and no FFI | none | property "every offset used is in `1..produced`"; reference-model comparison. Plant: `>` to `>=` in the offset check | engine defects | excluded (memory) once the analyzer confirms no FFI; logic case tested |
| CWE-787 out-of-bounds write | as above | none | a typed-array write past the end is **silently dropped**: the decoder asserts its final cursor equals the computed size. Plant: inject an allocator one byte short | engine defects | as above |
| CWE-190 integer overflow | numbers do not wrap; budgets keep sums far below 2^53; no bitwise arithmetic on sizes | none | `decodedSize` with synthetic lengths whose sum exceeds 2^31 and 2^32. Plant: `\| 0` on the running sum. (A real stream that large cannot be built in a test.) | none known | **open, tested, exempted** |
| CWE-704 / 681 conversion | none today (F1, F3) | none | type and range matrix for every argument of every export; round-trip over legal parameters. Plant: remove the `maxMatch` check | hostile `valueOf` from a JavaScript caller, covered by the matrix | **open, tested, exempted** |
| CWE-20 malformed input | none | none | rejection corpus per operation and position; truncation at every byte; one trailing byte; offset 4097; fuzz. Plant: accept a short stream | semantic validity of well-formed data is the caller's | open until the registry's corpus items map |
| CWE-843 type confusion | TypeScript types vanish at run time | none | the same matrix with strings, objects, `null` | as above | open |
| CWE-502 deserialization | tokens are built from four integers; data chooses no class or code | none | a targeted test that each token has exactly the three keys; malformed-input fuzz. Plant: copy an extra field from input | none known | open: decoder proof not live |
| CWE-674 recursion | the source has no recursion | analyzer rule | plant a direct self-call | **mutual recursion is not detected**: the analyzer matches only a function calling itself (`analyzer.ts` near line 591) | open |
| CWE-407 algorithmic complexity | not excluded: `encode` is a search | none | the CWE-400 comparison counter | caller-chosen parameters | open |
| CWE-209 error leaks input | fixed message per code | none | property: no message contains input-derived text. Plant: interpolate the offset | stack traces show file paths | lane threat, tested |
| CWE-1321 prototype pollution | nothing parses objects or writes a computed key | none | analyzer rule. Plant: write `obj[key]` | holds in fact today | open: needs a live analyzer rule |
| CWE-208 timing | the library handles no secret by contract | none | not tested | **compressed length and encode time depend on content.** Mixing a secret with attacker-chosen data in one `compress` call leaks it (the CRIME family). The README must say so | excluded `no_secret_inputs`, with that warning |
| CWE-94, 78, 22, 79, 89, 116, 117, 1333, 362, 367 | no eval, process, file, UI, database, log, regex or thread use | capability audit | analyzer run; plant an `eval` and a `node:fs` import | the analyzer is static and bypassable | excluded where the analyzer rule is live, else open |
| CWE-415, 416, 476 | garbage-collected runtime, no FFI | none | analyzer | engine defects | excluded (`gc_runtimes`) once analyzed |
| CWE-326, 327, 330 | no cryptography or randomness in the library | none | analyzer | none | excluded |

The report lists all 29 classes of
[registry v2](data/weakness-registry-v2.json). `CWE-681`, `CWE-835` and
`CWE-209` are not registry classes; they are recorded as lane threats.

### 10.6 Property and fuzz runs that prove nothing

A campaign that generates nothing valid passes. So each states minimums.
Slice 4 asserted them only in the package's own tests, which are head content;
slice 4b (§11) has `Judge` check them too. Seeds are fixed in the tests, so
counts are reproducible.

| Check | Minimum |
|---|---|
| each property | 1,000 cases executed (not filtered out) |
| each fuzz target | 20,000 mutation iterations, all `pass`, from a non-empty committed corpus |
| accepted decodes | 1,000 inputs per target decode successfully |
| errors | **every** code in the Warrant file's error set is reached at least once across targets |
| clean report | no crash, timeout or out-of-memory entry |

Fuzz counts are kept by the target itself, since the engine does not report
them.

**Enforcement by the judge** is described under slice 4b in §11.

### 10.7 The test runner's own dependencies (P24, P25, P27)

Outside this pilot's slices, and tracked separately:

- `typescript/test-bootstrap` stays a library with no dependencies. Its CLI
  moves to a composition package, `typescript/test-bootstrap-cli`, on
  `cli-builder`.
- The CLI's runtime closure, `cli-builder`, `directed-graph` and
  `state-machine`, is tested from outside by
  `code/programs/typescript/<pkg>-test-cli`. Those programs depend on neither
  `cli-builder` nor `test-bootstrap-cli`, so the runner never tests itself.
  Until they are on Kiln, their file lists follow §3.4's interim rule.
- `cli-builder` takes an injected `pathKind(path)` for `file` and `directory`
  arguments and refuses them without one (P28). Until that and spec-text input
  remove both of its reads, it declares `fs:read` with target `*`, which the
  owner approved as an interim declaration (P29).
- Each of the three gets a committed Warrant contract under
  `code/specs/contracts/<pkg>/` and climbs the VER00 §3 ladder, with a CWE
  matrix, bounds, benchmarks and at least 95% line and branch.
- Nothing in that closure, nor `test-bootstrap`, `pbt` or `fuzz`, depends on a
  `*-contracts` package, because contract test kits run on test-bootstrap. They
  keep in-package mirrors of host interfaces, checked for drift.

## 11. Slices

Every slice is one pull request unless it says otherwise, with `BUILD` or Kiln,
or both, testing lz77. Negative controls are automated tests that copy the
package to a temporary directory, plant the fault and require a nonzero exit.
A slice that changes a gate path skips nothing and adds no records (§5.1).

### Slice 1: plugin core, npm plugin, and our test harness

**Files:** `code/packages/go/kiln-plugin/`, `code/kiln/plugins/npm/`,
`code/programs/go/kiln/pilotcmd.go` and `internal/pilot/` (replay, stage, hash,
run, trace, judge, report); **the reducer extension of §3.4** in
`ci/change_shards.py` and Go; lz77 `CHANGELOG.d/` with a `@file:` record for
every file, explicit `files` lists in `tsconfig.json` and `tsconfig.unit.json`;
lz77's tests moved to `test-bootstrap` (**new dev dependency**
`file:../test-bootstrap`, lockfile, `BUILD` install lines);
`test-bootstrap`'s `never-pass` preload; `BUILD` and `package.json` at 95% line
and branch with Node's thresholds and both includes (§4.3), and no hand-written
gate (§4.2, interim gap); the VER38 host contracts of §3.2, their Go mirrors and
adapters, and the drift check. Each new Go package gets `BUILD`, `README.md` and a changelog.

**Accept:** `kiln pilot run typescript/lz77 --no-skip` passes on all three
systems; no action input or output is a pattern except the fetch's; replay
vectors match Python, and `go/bitset` output is unchanged; the
core string check of §3.1 passes; on Linux a traced run has no undeclared read.

**Negative controls**, each a nonzero exit:

- a failing test; a type error;
- `undeclared-file`: plant `src/orphan.ts`, tracked and not declared;
- `declared-file-missing`: delete a declared file with no tombstone;
- `tombstoned-file-present`: add its tombstone and keep the file;
- a non-empty `include` in a compile tsconfig; a `files` list with one path more or less
  than declared; an import of a file that is not an input; an output written
  but not listed; a listed output not written;
- line coverage planted below 95%; branch coverage planted below 95%;
  `src/lz77.ts` missing from the report; an empty report; either include
  removed;
- each `Judge` source rule of §4.2 broken, as a Go test on fake ports;
- a test file with no tests; only skip and todo tests; `process.exit(0)` in
  the first test; no measured file loaded;
- a `node:coverage` comment in `src`;
- under `never-pass`: a test with no `expect`; one that catches its assertion's
  error; `TODO` or `SKIP`; a missing `asserted` marker; two copies of the
  library. Each fails `sabotage`;
- a test that reads `README.md`; unparseable output; a second claiming pack;
- a test that modifies a staged input.

The tracer fix of §4.4 is its own pull request and merges first. The traced run
here already meets §4.4's three conditions and §4.1's lookup list.

`never-pass` (P19) lands here, before slice 2 starts building the judge from
base.

### Slice 2: the shadow job

**Files:** `ci.yml` and the pilot's workflow and gate script (building the
judge from base), the marker (`shadow`), `kiln pilot validate`, the report.

**Accept:** §9's comparison is equal on three systems; the job summary names
the base commit the judge was built from.

**Negative controls:** zero packages planned fails; a comparison with one
differing test result is listed as a finding and blocks 5a; removing the job,
adding an `if:` or removing it from `needs` fails validation; a `skipped` job
result fails the gate; a marker added in a pull request is run by it; an
unwired `tests/new.test.ts` fails; a test name removed without `removed_tests`
fails; a head edit that makes `Judge` always pass does not change the verdict.

### Slice 3: harden lz77

**Files:** `CMP00-lz77.md` (first, or its own spec pull request),
`src/lz77.ts`, the tests, `README.md`, `required_capabilities.json`,
`CHANGELOG.md`, declarations.

**Accept:** §10.3 is implemented; 95% line and branch; `BUILD` and Kiln run
the new tests. Every changed expectation in `hostile_headers.test.ts` is listed
in the pull request, each replaced by a stricter assertion.

**Negative controls:** each planted bug in the CWE-400, 409, 190, 704, 787,
502 and 20 rows fails `unit`; an accepted trailing byte, an accepted offset of
4097 and a partial result on truncation each fail `unit`.

### Slice 4: the evidence actions

**Files:** the property, fuzz, bounds, integration and benchmark files with
tsconfigs and corpus, each with its `@file:` record; `package.json` gains **new dev dependencies**
`file:../pbt`, `file:../fuzz`, `file:../microbenchmark` and
`file:../ca-capability-analyzer`; `BUILD` gains matching install and build
lines; the `dep:` actions; declarations; marker `required_actions`; a weakness
report under the package.

This gives lz77 in-repo *dev* dependencies. It keeps no runtime dependency and
no dependent. `microbenchmark` and `rank-statistics` list third-party test
runners in their own dev dependencies; their `dep:` actions compile sources
only and run no third-party test tool.

**Accept:** each row of §3.5 is its own action; §10.4's name check passes;
every §10.5 row has a status; §10.6 minimums are met.

**Negative controls:** every "Plant" in §10.5 fails the named action; a
campaign below any §10.6 minimum fails; removing a required action fails; a
planted property failure prints no input bytes; removing a `dep:` input makes
a traced run fail.

#### Slice 4 as built (r7, in part)

**Done:** the `property`, `fuzz` and `bounds` actions, `dep:pbt` and
`dep:fuzz`, the §10.4 name check, `lz77/WEAKNESSES.md`.

**The §10.6 minimums are not enforced by the judge.** lz77's `property` and
`fuzz` tests assert them, and the run meets them, but the numbers and the
error-code list are in head's test files. The judge checks that the named tests
ran and passed, not what they counted. So this slice's "a campaign below any
§10.6 minimum fails" holds only while the tests keep their assertions.
Enforcement is slice 4b.

**Not done:** `integration`, `bench`, `audit` and their `dep:` actions.
`integration` cannot be a `ts-node-test`: that rule compiles and measures
`src/`, not `dist/`. `audit` needs a rule that hands the analyzer the source
text. Both need new rules in the plugin. So the "Plant"s of §10.5 that name the
analyzer (CWE-94, CWE-674, CWE-1321) have not been run.

**Q7:** no. The TypeScript Warrant compiler (`parseWarrant`) refuses
`lz77.warrant` at its header line. The 99 example and 45 claim tests are
written by hand and are **not Warrant-derived**.

Differences from the text above:

- The plugin gained two things. A package may split its tests over several test
  actions (each `*.test.ts` on disk must be run by some action). And
  `warrant-names`: `unit` has exactly one `warrant example <name>` per example
  block, `property` one `warrant claim <name>` per claim.
- Each test action is judged on its own coverage of `src/`.
- In slice 4, §10.6's minimums were checked by head's tests, not by `Judge`.
  Slice 4b, below, closes that.
- A Warrant test's name is fixed by the file, so it carries no CWE number.
- `dep:pbt` and `dep:fuzz` need an explicit `files` list in those packages.
  Both, the plugin change and a speed-up of `fuzzTarget`'s edge collection are
  judge changes (§5.1), so they must reach `main` in their own pull request
  before the lz77 one.
- The `decompress` fuzz target re-frames half its inputs (drops a partial token
  and fixes the count). Raw mutants reached only about 850 accepted decodes in
  20,000 calls, under §10.6's 1,000.
- `dep:rank-statistics` (for `bench`) will need `file:../rank-statistics` as a
  fifth dev dependency: an action finds a sibling through the manifest.
- Removing a `dep:` input fails at planning. A *traced* run cannot be shown to
  fail: `kiln pilot run` does not trace yet.
- §9 says `property` and `fuzz` output is not forwarded. `kiln pilot run` still
  forwards the report of a failed action. The tests put no input in it, so
  nothing leaks today, but the engine does not enforce it.

### Slice 4b: the judge enforces §10.6 (issue #23423)

**The hole.** A change could lower `CASES` or `ITERATIONS`, or shorten the
list of codes, in lz77's own tests, keep every name, and pass (CWE-693).

**The record.** A test states what it achieved by printing one line:

```text
kiln-evidence <kind> <value> <full test name>
```

| kind | value | printed by |
|---|---|---|
| `cases` | cases the property executed | each test of the `property` action |
| `iterations` | mutation calls of the campaign | each fuzz target |
| `accepted` | inputs the target accepted | each fuzz target |
| `code` | one error code the target was answered with | each fuzz target, once per code |

The runner turns a test's print into a `# ` comment line, escaping `\` and `#`
with a backslash; `Judge` undoes that. A number is 1 to 12 decimal digits. A
code is `[A-Z0-9_]+`. `Judge` fails (`evidence-record`, closed) a comment line
that starts `# kiln-evidence` and is not of this form, a record naming a test
the action does not declare, and a second `cases`, `iterations` or `accepted`
record for one test.

**What must be there.** The rules go by action name, as §10.4's do.

- `property`: every declared test has one `cases` record at or above the floor.
- `fuzz`: a **fuzz target** is a declared test whose own name starts
  `fuzz target `. The action declares at least one. Each has one `iterations`
  and one `accepted` record at or above the floors, and only a target may
  print records. A test named `fuzz target ...` in another action fails.
- A fault is `evidence-missing` or `evidence-below-floor`.

**Evidence is not removed.** The floors and codes are judged only where they
are declared, so `validate` also refuses, in the one change that tries it:

- removing the `property` or `fuzz` action, or changing its rule, however it is
  listed (`evidence-removed`);
- fewer `fuzz target ` tests in `fuzz` than base has (`evidence-removed`). A
  renamed or replaced target keeps the count;
- fewer tests in `property` than base has (`evidence-removed`). One moved to
  `unit` counts as gone; a renamed one keeps the count;
- a base `property` test name found in any other action's tests at head, even
  with the count unchanged (`evidence-removed`, naming the test and both
  actions);
- a base fuzz target found elsewhere at head: in another action, with or
  without the prefix, or in `fuzz` without it (`evidence-removed`). Names are
  compared exactly, suites included, after removing that one prefix from the
  test's own name. Case is not folded; a change of case already drops the base
  name. Both name rules ask only where head has the name, so such a name lives
  in one action only, and copying it elsewhere is refused too. A test moved
  *and* renamed to a new name is not seen (CWE-693 remainder: no stronger than
  weakening the body);
- removing the marker of a package that has a `property` or `fuzz` action at
  base, whether or not it raises a floor (`evidence-marker-removed`);
- removing a marker that has `evidence_floors` (`evidence-floor-lowered`), so
  that removing and re-adding it over two changes cannot reset them;
- where base declares the contract, a head `unit` or `property` that does not
  (`contract-undeclared`).

**Floors.** The plugin, which is built from base, holds 1,000 cases, 20,000
iterations and 1,000 accepted. A marker may raise one with
`"evidence_floors": {"cases": n, "iterations": n, "accepted": n}` (any subset,
whole numbers from 1 to 1,000,000,000). A value below the plugin's has no
effect. `kiln pilot validate` compares base's marker with head's and fails
(`evidence-floor-lowered`) a floor that head lowers or drops. The marker is a
gate path, so a raise is an engine change.

**Error codes.** They come from the package's Warrant file, not from the test.
`Judge` reads the `error Name = A | B | C` lines of each Warrant file the
package declares, and fails (`evidence-code-missing`) a code with no `code`
record from any target, and (`evidence-code-unknown`) a record of a code the
file does not state, which is every code when the package declares no file. A
code is at most 64 characters. An `error` declaration is read on one line; any other
shape is refused (`contract-unreadable`). `validate` reads base's copy and
head's, and fails (`contract-error-removed`) a code base states and head does
not. There is no retirement path for a code yet: removing one is refused.

The `fuzz` action does not declare the Warrant file as an input, so that a
base judge from slice 4, which refuses one there, still passes this change.
`Judge` reads it through the inputs `unit` and `property` declare. **Owed to
slice 6:** before `fuzz` may be skipped, its digest must cover the contract.
It is done tool first, in two pull requests: the first has the plugin accept
`fuzz` declaring the contract; the second, once that is on base, has lz77
declare it.

**What it still does not show.** The records are printed by head's test code.
The gate stops a number or a list from being quietly lowered; it does not stop
a test that prints a false number, or a target that does no real work per call
(§5.4: tests can be weakened in place). **So the floors are advisory, not a
trust boundary, until base-built `pbt` and `fuzz` engines emit the records.**
That is the tracked follow-up "engine-emitted evidence records": a tool-first
change, due before the gate is relied on and before slice 6.
Its design and the decisions taken on it are in
[KILN23](KILN23-engine-evidence-records.md). It is friction, not a trust
boundary against a hostile author. It adds `typescript/kiln-evidence`, its
preload, and the test-code scan with its allowlist to the engine digest (§5.2).
Its spike E0 is **open**: proven on Linux only
([results](KILN23-e0-results.md)), and no later step of it may merge until
Windows and macOS are proven (DECIDED (coordinator, 2026-12-28, from E0 Linux
results), KILN23 §9.2).

### Slice 5: the flip, in two pull requests

**5a, native.** Marker `native`; `BUILD` stays and is still compared.
`publish.yml`, `npm_lockfiles.py` and the orphan validator learn the states.

**5b, retired.** Only after §8.1's 20 clean runs. Delete `lz77/BUILD`.

**Accept:** Kiln runs every action, unskipped, on three systems; the Go build
tool no longer discovers lz77 and its validators pass.

**Negative controls:** unmarked and BUILD-less fails; `retired` with a `BUILD`
fails; a marker for a missing package fails; removing the Kiln job fails;
`shadow → retired` in one step fails; 19 clean runs, or one unresolved finding,
fails `kiln-pilot-history`; a release of a retired package is refused.

#### Slice 5a as built

lz77's marker says `native`; `BUILD` stays and the gate compares the two as
before. The gate needed no change for the state itself (§9.1).

- **Orphan validator.** The build tool's repository scan drops only
  `ORPHAN_PACKAGE_ROOT_UNLISTED`, and only for a root whose marker is a regular
  file, names that package and says `retired`, with no repeated field. An empty
  `BUILD`, any other marker and any read failure stay refused. The shared
  snapshot contract of
  [spec 12](12-build-system.md) is unchanged, so its fixtures are too.
- **`npm_lockfiles.py`.** A package with a marker, whatever it says, needs a
  lockfile if it has a `package.json`.
- **`publish.yml`.** `parse-tag` refuses before anything is built. It reads the
  marker both at the released commit and on `main`: an older commit still has
  its `BUILD`, and `main` says the package has moved on. It accepts only no
  marker, `shadow` or `native`. As §5.4 says of the rest of that workflow, the
  step is content of the tagged commit; reading `main` adds nothing against a
  commit whose workflow removed the step.
- **No move to `retired` yet (divergence from §8.1).**
  `kiln-pilot-history` is not built, so nothing can show the 20 clean
  comparisons. `kiln pilot validate` refuses every move to `retired`
  (`retire-unproven`) until it is.

**What 5b therefore owes, in order**, because the validator is built from base:

1. A pull request that adds `kiln-pilot-history` and replaces the
   `retire-unproven` rule with its verdict.
2. The retirement: delete `BUILD` and tombstone `@file:BUILD` (lz77 declares
   it, so deleting it alone fails `declared-file-missing`), move the marker to
   `retired`, remove the `ci-package-durations.json` entry, and show the build
   tool's change detection behaves (§8.3).

#### Slice 5b, the history check

The retirement is two pull requests. The first, described here, adds the check
and lets it lift `retire-unproven`. The second retires lz77.

**The evidence is the reports of past runs.** Nothing is committed. The check
asks the CI service for runs of `.github/workflows/ci.yml`, event `push` or
`schedule`, branch `main`, head repository this repository, and reads each
run's jobs and its `kiln-pilot-report-<runner>` artifacts. A `pull_request` or
`workflow_dispatch` run is never evidence. A record file in the repository was
rejected: any self-merged pull request could write it.

**A run that says `main` may not be of main.** A tag named `main` gives a run
the same `head_branch`, and such a tag can point at a commit whose `ci.yml`
uploads made-up reports. So:

- a clean comparison counts only if the run's commit is the base commit of the
  change being judged, or an ancestor of it. The check asks
  `compare/<base>...<run's commit>` and takes `identical` or `behind` (with the
  run's commit as the merge base); `ahead` and `diverged` are not counted. This
  holds for push and schedule runs alike, one request per commit;
- an **unclean** comparison stops the count wherever its commit is, so a main
  run newer than the base still cannot be hidden;
- the run list names no ref, but it gives the ref of each reusable workflow the
  run called. One of this repository that is not `refs/heads/main` fails the
  check.

The requests are made with the runner's `gh` program, not Go's HTTP client:
the kiln binary is also the sandbox's helper, and linking `net` would make it
depend on the C library.

**The job.** The job id is `kiln-history` and its name is `kiln-pilot-history`.
(The id differs from §8.1's name because the base validator of slice 5a reads
any "CI gate" line holding both `kiln-pilot` and `.result` as a misuse of the
pilot's result, so it would refuse the pull request that adds the job.) It has
no `if:`, holds `contents: read` and `actions: read`, and only calls the
reusable workflow `.github/workflows/kiln-history.yml`. That checks out head as
data and base, builds Kiln from base, and runs `kiln pilot history`, with
absolute paths under `$GITHUB_WORKSPACE`. It runs no head code. The calling job
is fixed like the pilot's (§8.2 rule 6) and the called file is fixed byte for
byte, so changing either takes two pull requests. It is a file of its own
because steps written in `ci.yml` would take `ci.yml`'s top-level `env`
(`BASH_ENV` among them) and `defaults`, which a called workflow does not.
"CI gate" requires `success`. When no marker moves to `retired` it asks the
service nothing and passes. The one case in which it passes without building
anything is a base that has the pilot gate and no history check, because that
base's validator refuses every retirement; a base with no gate fails.

**What one run says about one host.** The hosts are `ubuntu-latest`,
`windows-2025` and `macos-latest`; all three are required. A run is a
*comparison* for a host if its pilot job for that host reached the gate step.
A run whose job was never created, was skipped, was cancelled before the gate
step, or has steps showing it failed before that step compared nothing: it
neither counts nor breaks the count. A completed job that is neither skipped
nor cancelled and lists **no steps** may have run the gate, and is unclean. A comparison is
**clean** only if all of this holds, and is **unclean** otherwise:

- the job's conclusion is `success`, and it ran the gate in one attempt only
  (a re-run could replace an earlier finding);
- the run holds at least one unexpired report of that name, and every one is a
  readable `kiln-pilot-gate-report/1` for the run's own commit and the host's
  OS, not a bootstrap, passed, with no failures;
- it lists the package once, in state `native`, with Kiln passed, the
  comparison run and `findings` an empty list.

**The verdict.** For each host, walking runs newest first: every comparison is
clean until the count reaches **at least 20** and the oldest and newest of the
counted runs are **at least 7 days** apart (by the run's creation time). An
unclean comparison before that fails: a finding is "unresolved" until 20 clean
comparisons over 7 days follow it. The newest comparison is **at most 72 hours
old**, so that a pilot that stopped running proves nothing. Shadow runs are not
counted (a shadow report is unclean), so the count starts at the native move.
Runs of the commit under judgement are left out.

**Fail closed.** Any request that fails, any answer that does not parse, a list
out of order, a page of runs that is empty or short while fewer than the
service's `total_count` (or the 1,000 it will list) have been seen, a list that ends first, or more than 2,500 runs looked at is
"not proven". So is a missing token.

**Cost.** One request per run looked at, plus the reports and one comparison
per counted commit. `macos-latest`
runs only on the daily schedule, so push runs are asked for only while Linux or
Windows is undecided. About 800 requests today, against the job token's 1,000
an hour; over that the check fails and is re-run later.

**How `validate` and the job meet.** The validator runs in the pilot's job,
which has no `actions: read`. It accepts a move to `retired` only when head's
`ci.yml` and `kiln-history.yml` wire the history job exactly, and "CI gate" then needs both. In the
history job the same rule is decided by the evidence itself. Without either,
it refuses. The `gate-removed` rule covers the history command's source.

**Not held by this.** The report is written on a machine that has run `main`'s
package code, which can alter it (§5.4). Someone with write access can delete
runs, and with them their findings, or make a tag run that stops the check.
`ci.yml`'s top-level `env` still reaches "CI gate" itself. The check does not ask whether the package
or Kiln changed during the counted runs. As §5.4 says, a pull request can still
edit "CI gate" itself, and an earlier one can weaken `main`.

**Negative controls** (tests on a fake service): 19 clean runs; 20 runs inside
7 days; a finding, a failed job or a missing, expired or foreign report among
them; a re-run; a stale newest run; one host missing; any failed request; no
token; a retirement that also edits `.github/`; the history job or its workflow
removed, edited or dropped from "CI gate"; clean runs of commits not on main; a
run that called a workflow by a tag; a short or empty page of runs; a failed
job with no step data.

### Slice 6: records, then skips

**Precondition (P17, P20):** the guard of §5.5 is merged, "CI gate" reads it,
and its negative controls below have been run against the real repository.

**Evidence records ([KILN23](KILN23-engine-evidence-records.md) §5, decided
2026-12-28).**

- **Precondition:** engine-emitted evidence records are required by the base
  judge, the test-code scan enforces, printed lines are refused, and `fuzz`
  declares the Warrant contract (KILN23 §7, E2-E8).
- **Requirement:** every run record of `property` and `fuzz` states the
  **effective floors** (the higher of the plugin's and the marker's) in the
  action definition, so they are part of the digest. A record without them, or
  with other floors than the judge computes, is refused.
- **Skipping,** for every action, needs a matching record produced on `main`:
  one already merged there, never the judged pull request's own. That is §6 and
  §7.2 rule 4 as written (KILN23 §9.1).

**Conditions from the spike (§4.4),** checked again before any skip: output
directories are created first; the classifier's tree includes the staged
`node_modules` and `uses` outputs; actions run `node …/tsc` and `node --test`,
never `npm run`. Negative controls: each condition removed gives a refused
trace, never a record.

Two pull requests change the engine (record checking, then skipping), so
neither carries records. The first lz77 records arrive with a later pull
request that touches no gate path.

**Accept, the demonstrations.** On Linux pull requests, from a base with
records, counted from the report:

| Change | Actions that run |
|---|---|
| nothing under lz77 or its inputs | **0**, not even `install` |
| a new file declared that no action lists (a document) | **0**; the file rules of §3.6 still run |
| `README.md` | **0** |
| `src/lz77.ts` | every action that reads `src`, with what they use |
| `tests/lz77.test.ts` | `unit`, `sabotage`, and what they use |
| the integration test file | `integration` **and `build`**, and what they use |
| `tsconfig.json` | `build`, `unit`, `sabotage`, **`integration`** |
| the property test file | `property` and what it uses |
| `test-bootstrap/`, `pbt/` or `fuzz/` | all; nothing is skipped and no record is added |
| `package-lock.json` or the Node pin | all |

"What they use" runs without a new record, since its digest is unchanged. On
macOS and Windows every row runs all actions.

**Negative controls:**

| Fault | Required result |
|---|---|
| empty log, or a corrupt record on base | everything runs |
| a corrupt or hand-edited record added by the pull request | fail |
| an undeclared file added, on a run that would skip every action | `undeclared-file` |
| `src` changed, no new record, on `pull_request` | `KILN_RECORD_STALE` |
| the same missing record on `push` | runs, listed, not failed |
| a record for a state that did not run traced (including on macOS) | `KILN_RECORD_UNPROVEN` |
| a record added while the tracer is unavailable | fail |
| a shard, record or revocation edited or deleted | `KILN_RECORD_REWRITTEN` |
| a failing test added and recorded, pushed twice | runs, red, both times |
| a digest revoked on the base tip after the pull request branched | runs |
| a revert of `src` to an older recorded state | runs |
| a gate path changed, including a Go module in Kiln's graph | nothing skipped; a record added there fails |
| `ci-full-build` label | nothing skipped |
| the pull request edits the calling job to force a skip, and changes lz77 | the guard fails, so "CI gate" fails |
| the pull request edits the calling job and adds a record | the guard fails, so "CI gate" fails |
| the pull request adds its own always-green job named like the guard | the guard fails, so "CI gate" fails |
| `test-bootstrap`, `pbt` or `fuzz` changed, for example a matcher that always passes | lz77 is judged by base's copy; nothing skipped, no record added |
| the guard has no successful run for the head commit | "CI gate" fails |
| `code/packages/package.json` added | the action runs and fails: a declared-absent path exists |
| a report that says `skipped` on macOS or on `push` | fail |
| a test that reads `README.md` or an absolute repository path | `KILN_UNDECLARED_READ` or a failed read, never a pass |

## 12. Where existing specs disagree

None of these specs is edited here. Accepting KILN22 accepts the deviation for
this one package.

| # | Existing text | This spec |
|---|---|---|
| C1 | KILN17:534 and :689: no cross-run reuse of `exec` products; reuse is the owner's decision | Reuses **no product**. It skips a verdict, from a new record. lz77's `dist/` has no consumer outside this graph |
| C2 | KILN00 §10.2 (757): only trusted runs write shared records | Records are written by pull-request authors, and accepted only when the gate ran them (§7.2) |
| C3 | KILN00 §10.5: the daily run writes tombstones | A revocation is added by pull request |
| C4 | KILN04:152: only trusted forced full builds trace | Pull-request runs trace, to enforce declarations; they write no manifest |
| C5 | KILN04 §2-3: the weak key holds the runner image | The record holds tool versions, not the image |
| C6 | KILN05:152-153: static tools only | A separate pilot profile admits dynamic Node (§4.1). KILN05 is unchanged |
| C7 | KILN07 is closed to `go/bitset`, with `@recipe` and one shard schema | The reducer is **extended** for `@actions:` keys (§3.4), and records use a second, chainless schema in a subdirectory |
| C8 | KILN17 §7.3, §7.4, §8, §13: import analyzer, generated registration, memo, contract phase first | None is built. The plugin declares no capabilities and a test restricts its imports; weaker than §7.3 |
| C9 | KILN17 §4.2 lists no `run` hook | Actions are `exec` steps run by the core |
| C10 | KILN18 §9.2 (974): slice S1 is `go/bitset` at H2 | A TypeScript leaf goes first, at no more than H1. S1 is not replaced |
| C11 | KILN18 §9.1: the marker is KILN-BACKLOG C0's and lives under CODEOWNERS | The marker is `code/kiln/owners/`, protected by the base-built validator; CODEOWNERS is not relied on (P13) |
| C12 | KILN18 §9.1: a move back needs the old carrier | Followed. After 5b, moving back means restoring `BUILD` from git |
| C13 | KILN18 §9.1: "clean comparisons", no number; no comparison counted by a second job | 20 runs and 7 days, checked by `kiln-pilot-history` |
| C14 | VER37 §8.4 (draft): narrow keys only when actions are traced **and** isolated under KILN05 | Traced and staged, not KILN05-isolated |
| C15 | VER00 §3: E5 is required everywhere; no lane, no shipping | E5 is `not-live` for TypeScript, so lz77 does not meet the ship gate |
| C16 | VER00 §7.3: fuzzing uses `node:inspector` coverage | The existing engine takes hand-placed edges |
| C17 | KILN00 and KILN07 recipes select inputs by glob | This package's declarations list every path (P30); only a fetch's output is a pattern |
| C18 | KILN00 §9.3: `PATH` is the tool directory, and only declared `pass` variables come from the host | `PATH` lists the probed tools' directories; Windows gets five host variables (§4) |

## 13. Not claimed

- No hermeticity: the runner image is trusted and unkeyed.
- No proof about lz77 for all inputs.
- No protection against a weakened workflow already merged to `main`, or a
  pull request that edits the "CI gate" job itself (§5.4).
- No assurance that tests assert enough.
- No time saving worth the machinery on lz77 alone. The point is to show the
  mechanism with its failure cases.
- Nothing about other languages' lz77 (issue #22587).

## 14. Open questions

Q1-Q3 of r2 are answered (P17-P19), and Q8 by the spike (§4.4); the other
numbers are kept.

| # | Question | Recommendation |
|---|---|---|
| Q4 | Records accumulate in the repository | Accept for lz77. Specify pruning before a second package |
| Q5 | A runner image update does not invalidate records | Accept; `main` and the daily full build cover it |
| Q6 | Does a public-export test satisfy E2 for a package with no capabilities? | Say so in a VER00 amendment; until then do not report E2 passed |
| Q7 | Can the TypeScript Warrant compiler express lz77's claims? | Try in slice 4. If not, hand-write and report as not Warrant-derived |
| Q9 | A change to the analyzer makes lz77's records stale, so that author must re-record lz77. A change to `test-bootstrap`, `pbt` or `fuzz` leaves lz77 unrecorded until a later pull request records it (§5.1) | Accept for one package; before scaling, key on published artifact digests (VER37 §8.3) |
| Q10 | Which rungs can be declared live, and where is that policy? | None until VER01's policy data exists |
| Q12 | P30 asks for explicit inputs and outputs. Two things are still not listed file by file: the fetched `node_modules` tree, and the engine sources of §5.2, which come from `go.mod` and directory patterns until those packages are on Kiln | Accept both for the pilot: the lockfile lists every fetched package with its hash; the engine digest only ever causes more runs. The owner has not confirmed this |
| Q11 | **Answered by the repository (r6):** #22552 merged, and `test_macos_daily_only_ci.py` refuses a macOS runner on a pull request or a push. `kiln-pilot` follows (§9.1) | Closed |
