# HLD01 — Host ports for `human-language-data`

Status: proposed. Survey and design only; no production code has changed.
Tracking issue: #22975. Related: #22857 (remove `spyOn`), the Vitest exit.

Parents: [B06b](B06b-vitest-exit-and-host-ports.md) (Vitest exit, the host-port
rule, interim bridges), [D21a](D21a-typescript-capability-lane.md) (the
TypeScript capability lane these bridges will be replaced by),
[TF01a](TF01a-typescript-test-bootstrap.md) (the runner). CLAUDE.md rules
16 to 20.

## 1. The problem, in one picture

```text
today                                   target
-----                                   ------
library module --> node:fs              entry file (*-cli.ts)
               --> node:child_process        builds nodeHost(), passes ports
               --> setTimeout                     |
               --> process.std*                   v
                                        library core(ports, root, args) -> result
test --> vi.mock / vi.spyOn /                     ^
         fake timers reach inside       test passes in-memory and fault fakes
```

`human-language-data` is a validator and generator over the curriculum tree. It
reaches the host directly from library modules, so its tests can only control
those calls by patching modules and globals. CLAUDE.md rules 16, 17 and 20
forbid that. So the collaborators become parameters first, and only then does
the runner change.

## 2. Survey (measured at `83583e9774e`)

Counts are call sites in `src/`, comment lines excluded, found by regular
expression. They are not a type-checked call graph, so treat them as close, not
exact. Line lists are in the appendix.

| Host service | Sites | Files | Notes |
|---|---:|---:|---|
| filesystem (`node:fs`, `fs/promises`) | 269 | 30 | loader, shard readers, CLIs, lesson cache |
| `child_process` | 5 | 5 | all run a fixed Python reader script |
| timers | 2 | 1 | the 20 s deadline in `modality-owner-read.ts` |
| clock (`Date.now`) | 1 | 1 | `lesson-cache.ts`, orphaned temp age |
| randomness (`randomBytes`) | 1 | 1 | `lesson-cache.ts`, temp names |
| `process.stdout` | 25 | 16 | CLI output |
| `process.stderr` | 57 | 16 | CLI diagnostics |
| `process.argv` | 54 | 18 | CLI default parameters and main guards |
| `process.exitCode` | 20 | 18 | CLI main guards |
| `process.platform` / `getuid` / `pid` / `versions` | 13 | 7 | Python name, cache platform, cache key |
| `process.env` | 0 | 0 | `local-deps.mjs`, outside `src/`, reads it |
| network | 0 | 0 | |

Also ambient: `import.meta.url` is used to locate the curriculum root, the
package root, the cache directory and the five Python scripts.

`local-deps.mjs` (the `postinstall` hook) uses `child_process`, `fs` and
`process.env`. It is tooling, so rule 17 applies to it too.

### 2.1 The five child processes

| Module | Script | Mode | Deadline | Output cap | Kill |
|---|---|---|---|---|---|
| `modality-owner-read.ts` | `modality_owner_read.py` | async | 20 s | 64 MiB | `SIGKILL`, waits for `close` |
| `curriculum-membership-shards.ts` | `curriculum_membership_owner_read.py` | async | **none** | 128 MiB | default (`SIGTERM`) |
| `generated-hash-shards.ts` | `generated_hash_owner_read.py` | sync | **none** | 64 MiB | n/a |
| `book-generation-shards.ts` | `book_generation_owner_read.py` | sync | 30 s | 64 MiB | n/a |
| `mock-evidence-read.ts` | `mock_evidence_read.py` | sync | **none** | 64 MiB | n/a |

The three missing deadlines are a real weakness (CWE-400). The port makes them
visible; changing the values is a separate, reviewed behaviour change.

### 2.2 What the tests patch today

| Technique | Uses | Replaces | Becomes |
|---|---:|---|---|
| `vi.mock("node:child_process")` | 1 (`modality-owner-read`) | `spawn` | fake `ProcessSpawner` |
| `vi.useFakeTimers` | 2 (same file, with 2 `advanceTimersByTimeAsync`, 1 `useRealTimers`) | the 20 s deadline | fake `Scheduler` |
| `vi.spyOn(process.stdout, "write")` | 27, in 8 files | CLI output | recording `Reporter` |
| `vi.spyOn(process.stderr, "write")` | 35, in 9 files | CLI diagnostics | recording `Reporter` |
| `vi.spyOn(loader, "loadEverything")` | 1 (`spanish-a1-mock-audit`) | proof the whole corpus is not loaded | recording `ReadFs`: assert no other track is read |
| `vi.spyOn(declarations, "scanFontDeclarations")` | 1 (`font-declarations`) | inspection counter through two callers | optional `onInspect` parameter on both callers |
| `vi.spyOn(mockEvidenceReader, "readMockEvidence")` | 1 (`mock-assessment`) | swaps a directory between audit and read | wrapping `ProcessSpawner` that swaps, then delegates |
| `process.stderr.write = ...` | 1 (`chapters-shards`) | CLI diagnostics | recording `Reporter` |
| `Object.defineProperty(process, "getuid", ...)` | 1 (`lesson-cache`) | a platform with no `getuid` | host facts passed to `hostCachePlatform` |
| `vi.restoreAllMocks` / `clearAllMocks` / `mocked` / `fn` | 10 / 1 / 1 / 2 | bookkeeping for the above | deleted |
| `vi.setConfig({ testTimeout })` | 1 (`level-gate`) | per-file timeout | timeout argument on the tests |
| `globalSetup`, `setupFiles` | 1 each | lesson and narration caches | section 3 |

The CI-S16 allowlist
(`code/specs/data/monkey-patching/allowlist.json`) has 20 keys for this
package. Each slice that removes a use lowers its entry in the same change. The
`src/shard.ts`, `loader-guards` and `doc-shard` test hits are comments that
mention `vi.spyOn`, not calls.

Vite-only features also block the runner swap: `import.meta.glob` in 15 test
files (the corpus, figure-target, integration and root-ledger entrypoints), and
`beforeAll` / `afterAll`, which test-bootstrap names `before` / `after`.

## 3. The lesson-cache global setup

Today:

1. `tests/setup/warm-lesson-cache.ts` is Vitest `globalSetup`. It runs once in
   the main process, enables both caches, narrates the corpus (which loads every
   lesson), then disables them. Failures are swallowed so that tests report them.
2. `tests/setup/lesson-cache.ts` is `setupFiles`. In each worker it calls
   `configureLessonCache` and `configureNarrationCache`, which set module-level
   state that `loader.ts` and `narration-cli.ts` consult.

Under test-bootstrap. The packages already migrated (for example
`forme-deploy-runner-fs-adapter`, `aes`) run `node --test` with
`--experimental-transform-types --import ./tests/resolve-ts.mjs`; test-bootstrap
supplies `describe`, `it`, `expect` and has no global-setup feature, and Node 22
has no `--test-global-setup` flag (checked on v22.23.5). So:

```text
package.json "test:coverage"
  node tests/setup/warm-lesson-cache.entry.ts   # step 1: its own process, once
  && node --import ./tests/resolve-ts.mjs
          --import ./tests/setup/lesson-cache.ts    # step 2: in every test process
          --test ...
```

* Step 1 keeps today's body; only the way it is started changes.
* Step 2 relies on Node passing `--import` to each per-file test process. The
  swap PR must prove it: a test asserts `lessonCacheFor(realRoot)` is defined.
* Warming must not count toward coverage, and must not be able to satisfy it.
* Worker memory and count move from `vitest.config.ts` to flags:
  `--max-old-space-size=4096` and `--test-concurrency=1` on Windows and macOS.
  An npm script cannot branch on the platform, so a small
  `tests/run.mjs` entry file chooses the flags.
* The 30 s budgets become `--test-timeout=30000`. Whether that flag also bounds
  hooks the way `hookTimeout` did must be checked, not assumed.
* Tests must run from the `.ts` sources, not from a compiled `dist-test/`
  (the forme-capability style). A compiled layout is one directory deeper and
  would break every `import.meta.url`-relative path listed in section 2.

## 4. The ports

These are **hand-written interim bridges** (B06b "Interim bridges"), shaped
after D21a's operations so the generated lane can supersede them. Two
differences from D21a are forced by the code and recorded as gaps:

* they are mostly **synchronous** (269 synchronous-style sites; D21a v1 offers
  only async `fs`), and
  Synchronous ports are what ships now; moving to async is a later change tied
  to D21a, not part of this plan.
* they take host paths, not `RelPath` handles, so they do **not** attenuate
  authority. They make the authority visible and fakeable. They are not a
  sandbox.

Bytes are `Uint8Array`. No `Buffer`, `Stats`, `Dirent` or `ChildProcess`
crosses a port. Ports live in `src/ports.ts` (types only).

### 4.1 `ProcessSpawner`

The smallest useful authority is not "run a command". It is "run one of these
five readers", so the port cannot express anything else. Which interpreter and
which script file is the adapter's business.

The port is closed, and the adapter holds these rules:

* there are exactly five readers, the members of `OwnerReader`, and each maps to
  one script path that is a constant in the adapter;
* there is no free-form argv: the only argument is that script path;
* no interpreter path comes from input. The adapter picks `python3` or
  `python` from the platform, and nothing else;
* request data reaches the script only on stdin;
* a value outside the union (a cast, or plain JavaScript) is refused at run
  time, with a negative control.

This is a recorded exception to D21a §5.7, which grants no interpreter.
Replacing the readers is tracked in #23053.

```ts
export type OwnerReader =
  | "modality" | "curriculum-membership" | "generated-hash"
  | "book-generation" | "mock-evidence";

export interface ReaderLimits { maxOutputBytes: number; timeoutMs?: number }

export type ReaderOutcome =
  | { kind: "exited"; code: number | null; stdout: Uint8Array } // null = killed by signal
  | { kind: "spawn-failed"; cause: Error }
  | { kind: "output-limit" }
  | { kind: "timed-out" };

export interface SyncReaderSpawner {
  runReader(reader: OwnerReader, input: string, limits: ReaderLimits): ReaderOutcome;
}

export interface ReaderChild {
  send(input: string): void;                      // write and close stdin
  onStdout(listener: (chunk: Uint8Array) => void): void;
  onError(listener: (cause: Error) => void): void;
  onClose(listener: (code: number | null) => void): void;
  kill(signal: "SIGKILL" | "SIGTERM"): void;
}
export interface AsyncReaderSpawner { spawnReader(reader: OwnerReader): ReaderChild }
```

* The adapter drains stderr and never exposes it, which keeps today's rule that
  Python exception text is not logged.
* `mock-evidence` parses a structured diagnostic from stdout when the exit code
  is non-zero, so `exited` always carries stdout.
* The async port stays event-shaped because the tested property is ordering:
  "do not settle before `close`". A promise-returning port would move that
  logic into the adapter, out of reach of unit tests.
* A consumer takes `SyncReaderSpawner` or `AsyncReaderSpawner`, never both
  unless it needs both.

### 4.2 `Scheduler`, `Clock`, `TempNames`

```ts
export interface Scheduler { schedule(ms: number, fn: () => void): { cancel(): void } }
export interface Clock { nowMs(): number }
export interface TempNames { next(): string }   // adapter: pid plus 64 random bits
```

The wall-clock reads in tests that bound elapsed time (`Date.now`,
`performance.now`) measure real performance and stay real.

### 4.3 Filesystem

Split by action, so a reader is never handed a writer.

```ts
export type FsErrorKind =
  | "NotFound" | "NotDirectory" | "PermissionDenied" | "Busy"
  | "AlreadyExists" | "NotEmpty" | "TooManyLinks" | "Io";
export interface FsFailure extends Error { kind: FsErrorKind; code?: string }

export interface Entry { name: string; kind: "file" | "dir" | "symlink" | "other" }
export interface Stat { kind: Entry["kind"]; size: number; mtimeMs: number }

export interface ReadFs {
  readText(path: string): string;
  readBytes(path: string): Uint8Array;
  lstat(path: string): Stat;          // never follows the final link
  stat(path: string): Stat;           // follows; only where the code follows today
  list(path: string): Entry[];
  realPath(path: string): string;
}
export interface AsyncReadFs { readText(path: string): Promise<string> }

export interface WriteFs {
  writeText(path: string, text: string, options?: { exclusive: boolean }): void;
  makeDir(path: string, options?: { recursive: boolean }): void;
  rename(from: string, to: string): void;
  removeFile(path: string): void;
  removeTree(path: string): void;
  makeTempDir(prefix: string): string;
}
```

* There is no `exists`. The 31 `existsSync` calls become a pure helper
  `statOrUndefined(fs, path)` that treats only `NotFound` and `NotDirectory`
  as absent, matching `isAbsentErrno`. **This changes behaviour** where
  `existsSync` hid `EACCES`; each such site is reviewed and tested in its
  slice.
* `code` keeps the errno string so that current messages do not change.
* `lesson-cache.ts` needs descriptor operations (`O_NOFOLLOW`, `fstat`,
  exclusive create). It already has a seam, `CachePlatform`. Extend that seam
  to cover its remaining `fs` calls instead of widening `ReadFs`.

### 4.4 Output

```ts
export interface Reporter { out(text: string): void; err(text: string): void }
```

Text is written exactly as given, with no added newline, because several CLIs
emit byte-exact documents. `assessment-artifact-cli.ts` already takes `out` and
`err` like this. CLI cores **return** an exit code; only the entry assigns
`process.exitCode` and reads `process.argv`.

## 5. Assembly

Concrete adapters are built in exactly two places:

1. `src/host/node.ts`: the only module that imports `node:fs`,
   `node:child_process`, timers or `process`. It exports
   `nodeReadFs()`, `nodeWriteFs()`, `nodeReaders()` and so on, one capability
   each. There is no `nodeEverything()` bag.
2. Each `*-cli.ts` main guard: it picks the adapters that command needs and
   passes them to the core. A `--check` command gets no `WriteFs`.

Library cores take ports as required parameters, with no native default. The
difficulty is size: 373 test and case files import `loader`, and `language-ladder`
and `script-ductus` import `loader`, `shard`, `generated-hash-shards` and
`curriculum-membership-shards` from source. So the cores become factories
(`createLoader(ports)` and the like), and one temporary facade bridges callers.

### 5.1 The temporary facade (a rule-17 migration gap)

**Generation gap, recorded explicitly:** the facade binds the node adapters to
today's function names, which is a native default that CLAUDE.md rule 17
forbids. It is allowed only as a migration step, under these conditions.

* It is **one module**, `src/host/facade.ts`, at the application boundary. No
  library module imports it, and `index.ts` does not re-export it. A test
  checks both.
* Every name it binds is on a **shrink-only list**,
  `tests/support/facade-names.json`. Two checks hold it, as the Vitest ratchet
  does (B06b, "The per-manifest ratchet"):
  * **In CI, against the base ref (the gate).** A check run with
    `--base-ref origin/main` reads the list as the base has it and fails if the
    current list, or the facade's exports, hold a name the base list does not.
    Nothing in the pull request can widen that set: the in-test pin and the list
    can both be edited, the base ref cannot. It is skipped only while the base
    has no list, which is how the A5 PR that creates the facade passes. A base
    ref that cannot be read is a failure, not a skip. Once the base has a list,
    deleting and recreating it does not reset the check.
  * **In the tests (local early warning).** The facade's exports must equal the
    list, and the list must be a subset of the names seeded when the facade is
    created, pinned in the test itself.

  Removing a name passes both; adding one fails.
* **Negative control for the CI gate:** a unit test gives the check a base list,
  then adds a name to the list, the facade and the pinned seed together, and
  requires the check to fail. A second control for the in-test pin adds a name
  to the list and facade only.
* **Removing it is the exit criterion of Phase A.** Phase A is not done while
  `src/host/facade.ts` or the list exists.

Compiled entry paths (`dist/*-cli.js`) do not change; `package.json` scripts,
CI workflows and `script-ductus` depend on them.

## 6. `required_capabilities.json`

The current manifest is wrong: it says no process access is needed, and the
package runs Python. It also omits several writers. **Slice A0 corrects it to
declare what the code already does.** That makes the declaration match reality
and grants no new authority. The A0 PR body calls the change out for the owner;
it does not wait for approval, because it is reversible (owner's standing
order). The additions:

| category | action | target | why |
|---|---|---|---|
| `proc` | `exec` | `python3` | the five owner readers |
| `proc` | `exec` | `python` | the same, on Windows |
| `proc` | `signal` | `python3`, `python` | deadline and output-cap kill |
| `time` | `sleep` | `*` | reader deadlines |
| `time` | `read` | `*` | orphaned cache temp age (test-only) |
| `rand` | `read` | `*` | cache temp names (test-only) |
| `stdout` | `write` | `*` | CLI output |
| `fs` | `read` | `../../learning/human-languages/data/scripts/*_owner_read.py`, `*_evidence_read.py` | already inside the read grant; listed for the launcher |

and the writes made by `shard-cli`, `doc-shard-cli`, `assessment-artifact-cli`,
`spanish-a1-mock-audit-cli`, `root-slug-splits-cli` and the script-owner
evidence generator. A0 enumerates each target from the code's own path
constants and scopes it narrowly, file by file or directory by directory as the
code really writes, including the `create` and `delete` actions that staging
and renaming need. `doc-shard-cli` writes outside the curriculum tree
(changelog shard directories), so its targets are listed exactly. The manifest's
`justification` text, which denies process access, is corrected too.

D21a §5.7 says interpreters have **no** program profile and cannot be granted in
the TypeScript lane. These five Python readers are a recorded exception behind
the closed port of section 4.1. Replacing them is tracked in #23053.

## 7. Fault fakes and CWE suites

Fakes live in `tests/support/fakes/`. Each is small: an in-memory implementation
plus a list of scripted faults. No fake reads the real host. Each suite needs a
negative control: with the guard removed (or the fault not injected) the test
must fail.

| Port | Fault | What must happen | CWE |
|---|---|---|---|
| reader | spawn failure (`ENOENT`, `EACCES`) | rejects with "could not start"; no detail leaked | 754, 209 |
| reader | silent child, scheduler fired | `SIGKILL`; not settled until `close` | 400, 772 |
| reader | partial stdout then exit 0 | invalid-JSON error, never a partial map | 354, 20 |
| reader | non-zero exit with plausible stdout | rejected | 754 |
| reader | output over the cap | killed and rejected | 770 |
| reader | extra, missing or wrong-typed `files` keys | rejected | 20 |
| reader | stderr-like text inside a diagnostic | only allow-listed path and kind appear | 209, 117 |
| read fs | `NotFound` | treated as absent only where absence is legal | 755 |
| read fs | `PermissionDenied`, `Busy`, `Io` | fails closed, never "not sharded" | 755, 636 |
| read fs | symlink or junction component | refused | 59 |
| read fs | `..` or absolute owner name | refused | 22 |
| read fs | swap between `lstat` and read | refused, or the anchored reader is used | 367 |
| write fs | failure at each step of staged install | previous output intact, staging removed | 459, 460 |
| write fs | exclusive create on an existing name | refused | 367 |
| clock | jump forward past the orphan age | a live writer's temp may be swept; its write reports `not-written`, never corrupt | 367 |
| clock | jump backward, future `mtimeMs` | orphan is kept; no crash | 459 |
| scheduler | deadline fired after `close` | no kill, no double settle | 362 |
| reporter | `out` throws (broken pipe) | non-zero result, no half-written "ok" | 252 |

## 8. Migration plan

### Rules for every slice

* One PR per slice. Test count does not drop; no assertion is removed or
  weakened; line coverage stays at or above 85%.
* Lower the CI-S16 allowlist entries for what the slice removes.
* Add a `CHANGELOG.d` shard.
* Vitest stays the runner until the last step, so there is one coverage gate
  throughout.

### Phase A: introduce ports, still on Vitest

| Slice | Source | Tests changed |
|---|---|---|
| A0 ports, node adapters, fakes, manifest | new `src/ports.ts`, `src/host/node.ts`, `required_capabilities.json` | new `tests/support/fakes/*`, adapter contract tests |
| A1 readers, scheduler | `modality-owner-read`, `mock-evidence-read`, `curriculum-membership-shards`, `generated-hash-shards`, `book-generation-shards`, `mock-assessment`, `mock-book-prerequisites` | `modality-owner-read`, `mock-assessment`, `curriculum-membership-shards`, `generated-hash-shards`, `grouped-shards`, `modality-manifest` |
| A2 reporter, generators | `book-cli`, `figure-cli`, `narration-cli`, `modality-cli`, `assessment-artifact-cli` | `book-cli`, `figure-cli`, `narration-cli`, `modality-manifest`, `assessment-artifacts`, `assessment-prerequisites` |
| A3 reporter, other CLIs | `cli`, `shard-cli`, `doc-shard-cli`, `track-progress-cli`, `plan-cli`, `report-cli`, `gentle-ramp-cli`, `gentle-ramp-snapshot-cli`, `reading-reach-cli`, `mock-stem-coverage-cli`, `root-slug-splits-cli`, `script-owner-evidence-cli`, `spanish-a1-mock-audit-cli` | `cli`, `chapters-shards`, `track-progress`, `plan-cli`, `gentle-ramp`, `gentle-ramp-retirement`, `shard-cli` |
| A4 remaining injections | `font-declarations` callers, `lesson-cache`, `narration-cache` | `font-declarations`, `lesson-cache`, `narration-cache`, `spanish-a1-mock-audit` |
| A5 read fs, facade | new `src/host/facade.ts`, its shrink-only list and the base-ref CI check (with its negative control); `loader`, `shard`, `doc-shard`, every `*-shards` reader, `script-owner-*`, `assessment-*`, `equivalents`, `artifact-presence`, `mock-stem-coverage`, `gentle-ramp-retirement`, `root-slug-splits` | `loader-guards`, `async-loader`, the `*-shards` tests. Split A5 by module family if the diff passes about 1,000 lines |
| A6 write fs | writers in the CLIs, `generated-hash-shards` | `shard-cli`, `doc-shard`, `modality-manifest`, `book-cli`; staged-install fault suites |
| A7 runner-neutral tests | none | replace `import.meta.glob` with a listing helper in the 15 files; replace `vi.setConfig`; move `local-deps.mjs` logic behind ports (`local-deps.test.mjs`, `build-guards.test.ts`) |

| A8 facade removal, programs | the CLI entries compose their own ports; `language-ladder` and `script-ductus` compose theirs | their ledger-plugin and filmstrip tests |
| A9 facade removal, tests | delete `src/host/facade.ts` and the list | test and case files import a test composition module, `tests/support/corpus.ts`, that builds the cores from ports; one PR per file group, using the B1 to B12 lists below |

`tests/support/corpus.ts` is the test suite's own application boundary: it
imports the cores and passes them node adapters. It is test code, never shipped
and never imported by `src/`.

Until A8 and A9, the facade spares `language-ladder`, `script-ductus` and the
tests from signature changes: they only repoint their imports to it, in A5.

**Phase A exit criterion:** `src/host/facade.ts` and
`tests/support/facade-names.json` are gone.

### After A1: reader deadlines (behaviour change)

`curriculum-membership`, `generated-hash` and `mock-evidence` get timeouts in
their own PR, after A1. Each value is 5 times the runtime measured on Linux,
macOS and Windows (the slowest of the three), and the PR records the
measurements.

### Phase B: point imports at a local harness, still on Vitest

Add `tests/support/harness.ts`, which **only re-exports**: `describe`, `it`,
`expect`, `beforeEach`, `afterEach`, and `beforeAll as before`,
`afterAll as after` from Vitest. It does not wrap, patch or assign any global or
import (rule 20). Each slice changes only import
lines and hook names. 521 files under `tests/` import from `vitest` today; the
lists below cover all of them. Each PR also records a local dry run of its files
on `node --test` (in a scratch copy with the harness switched), so
incompatibilities surface slice by slice and not at the swap. The known one to
check: every matcher the files call exists in test-bootstrap.

#### B1 assessment and exams (top level) (36 files)

`assessment-artifacts.test.ts`, `assessment-prerequisites.test.ts`, `assessment.test.ts`, `bengali-assessment.test.ts`, `completion-plan.test.ts`, `exam-inventory-arabic.test.ts`, `exam-inventory-bengali.test.ts`, `exam-inventory-census.test.ts`, `exam-inventory-italian.test.ts`, `exam-inventory-latin.test.ts`, `exam-inventory-marwadi.test.ts`, `exam-inventory-persian.test.ts`, `exam-inventory-portuguese.test.ts`, `exam-inventory-shards.test.ts`, `exam-inventory-urdu.test.ts`, `exam-inventory.test.ts`, `external-capstone-plan.test.ts`, `external-capstones.test.ts`, `german-assessment.test.ts`, `gujarati-a1-writing-paper.test.ts`, `kannada-a1-writing-paper.test.ts`, `latin-assessment.test.ts`, `latin-prea1-task-shapes.test.ts`, `malayalam-assessment.test.ts`, `mock-assessment.test.ts`, `mock-manifest.test.ts`, `mock-stem-coverage.test.ts`, `persian-assessment.test.ts`, `persian-task-shapes.test.ts`, `plans.test.ts`, `russian-task-shapes.test.ts`, `sanskrit-assessment.test.ts`, `task-shapes.test.ts`, `urdu-a1-writing-paper.test.ts`, `urdu-assessment.test.ts`, `urdu-task-shapes.test.ts`

#### B2 shards and ownership (top level) (23 files)

`chapters-shards.test.ts`, `corpus-test-shards.test.ts`, `curriculum-membership-shards.test.ts`, `curriculum-shards.test.ts`, `doc-shard.test.ts`, `etymology-gap-pin-ownership.test.ts`, `feature-document-ownership.test.ts`, `figure-target-policy-ownership.test.ts`, `generated-hash-shards.test.ts`, `grouped-shards.test.ts`, `level-progress-owners.test.ts`, `modality-owner-read.test.ts`, `modality-shards.test.ts`, `punjabi-direct-owner-invariants.test.ts`, `reading-reach-floor-shards.test.ts`, `script-owner-declarations.test.ts`, `script-owner-evidence.test.ts`, `script-shards.test.ts`, `shard-cli.test.ts`, `shard-completeness.test.ts`, `shard.test.ts`, `sound-tag-shards.test.ts`, `tamil-inventory-ownership.test.ts`

#### B3 script, writing and figures (top level) (16 files)

`drivable-writing-cues.test.ts`, `figure-cli.test.ts`, `figure-filmstrip-sequence.test.ts`, `figure-filmstrip.test.ts`, `figure.test.ts`, `font-declarations.test.ts`, `glyph-coverage.test.ts`, `letter-anchoring.test.ts`, `letter-ledger.test.ts`, `lost-script.test.ts`, `nasal-macron.test.ts`, `pen-lift-prose.test.ts`, `script-closure.test.ts`, `script-inventory-queue.ts`, `script-pace.test.ts`, `writing-stages.test.ts`

#### B4 book, narration, CLI and loader (top level) (29 files)

`async-loader.test.ts`, `book-cli.test.ts`, `book-short-title.test.ts`, `book-tex.test.ts`, `book.test.ts`, `build-guards.test.ts`, `chapter-intro.test.ts`, `chapter-modality-book.test.ts`, `chapter-references.test.ts`, `chapter-title-stubs.test.ts`, `chapters.test.ts`, `cli.test.ts`, `frontmatter.test.ts`, `hash.test.ts`, `integration.test.ts`, `lesson-cache.test.ts`, `literal-markup.test.ts`, `loader-guards.test.ts`, `local-deps.test.mjs`, `manifest-path.test.ts`, `narration-cache.test.ts`, `narration-cli.test.ts`, `narration-cues.test.ts`, `narration.test.ts`, `parse.test.ts`, `plan-cli.test.ts`, `standalone-book.test.ts`, `track-progress.test.ts`, `validate.test.ts`

#### B5 curriculum analysis (top level) (part a) (21 files)

`activity.test.ts`, `banned-words.test.ts`, `continuity.test.ts`, `control-characters.test.ts`, `cousins.test.ts`, `cue-action-classification.test.ts`, `curriculum.test.ts`, `delivery-cue.test.ts`, `double-question-mark.test.ts`, `dravidian-root-identity.test.ts`, `drivable-instructions.test.ts`, `drivable-prefix.test.ts`, `equivalents.test.ts`, `etymology-coverage.test.ts`, `for-the-ear.test.ts`, `gentle-ramp-retirement.test.ts`, `gentle-ramp.test.ts`, `glossed-not-taught.test.ts`, `grammar-cells.test.ts`, `info-dump.test.ts`, `lesson-budgets.test.ts`

#### B5 curriculum analysis (top level) (part b) (20 files)

`level-gate-transition.test.ts`, `level-gate.test.ts`, `levels.test.ts`, `metalanguage.test.ts`, `modality-manifest.test.ts`, `modality.test.ts`, `payoff-summary-case.test.ts`, `queries.test.ts`, `ramp.test.ts`, `reachable-lessons.test.ts`, `reading-reach.test.ts`, `report.test.ts`, `root-homonym-regressions.test.ts`, `root-ledger.test.ts`, `root-slug-splits.test.ts`, `sound-tags.test.ts`, `spanish-a1-mock-audit.test.ts`, `strands.test.ts`, `timed-lesson-budget.test.ts`, `verbs.test.ts`

#### B6 per-language entrypoints and helpers (part a) (35 files)

`mocks/bengali/*` (all 7 importers); `mocks/chinese/`: `a1.test.ts`, `pre-a1.test.ts`; `mocks/malayalam/*` (all 7 importers); `mocks/marathi/`: `a1.test.ts`, `a2.test.ts`, `pre-a1.test.ts`; `mocks/sanskrit/*` (all 7 importers); `task-shapes/`: `arabic.test.ts`, `bengali.test.ts`, `chinese.test.ts`, `french.test.ts`, `german.test.ts`, `gujarati.test.ts`, `hindi.test.ts`, `italian.test.ts`, `japanese.test.ts`

#### B6 per-language entrypoints and helpers (part b) (35 files)

`task-shapes/`: `kannada.test.ts`, `latin.test.ts`, `malayalam.test.ts`, `marathi.test.ts`, `marwadi.test.ts`, `portuguese.test.ts`, `punjabi.test.ts`, `spanish.test.ts`, `tamil.test.ts`, `telugu.test.ts`, `urdu.test.ts`; `task-shapes/sanskrit/`: `a2.test.ts`, `b1.test.ts`, `b2.test.ts`, `c1.test.ts`, `c2.test.ts`, `pre-a1.test.ts`; `task-shapes/tamil/`: `b2.test.ts`; `task-shapes/telugu/`: `b2.test.ts`; `exam-inventories/*` (all 16 importers)

#### B7a Punjabi corpus cases (30 files)

`corpus/punjabi/`: `adds-punjabi-a1-full-mock-1-17723a1c.case.ts` through `adds-punjabi-a2-suchna-18186a2c.case.ts` in sorted order (30)

#### B7b Punjabi corpus cases (30 files)

`corpus/punjabi/`: `adds-punjabi-a2-suneha-18127a2c.case.ts` through `pins-punjabi-s-complete-pre-a1-writing-runway-f8d07819.case.ts` in sorted order (30)

#### B7c Punjabi corpus cases (25 files)

`corpus/punjabi/`: `pins-punjabi-s-meaning-first-response-and-writing-runway-d865e4da.case.ts` through `times-form-and-message-after-untimed-runways-c1d29a47.case.ts` in sorted order (25)

#### B8 Sanskrit corpus cases (24 files)

`corpus/sanskrit/*` (all 24 importers)

#### B9 Gujarati, Malayalam and Kannada corpus cases (38 files)

`corpus/gujarati/*` (all 17 importers); `corpus/malayalam/*` (all 11 importers); `corpus/kannada/*` (all 10 importers)

#### B10 remaining corpus cases and entrypoints (part a) (37 files)

`corpus/arabic/`: `pins-arabic-complete-pre-a1-writing-ramp-7b2cec28.case.ts`, `pins-arabic-continuity-73948ef0.case.ts`, `pins-arabic-lesson-content-budgets-df9b1d63.case.ts`, `pins-arabic-modality-21b2ec4e.case.ts`, `pins-arabic-root-ledger-2ffc83f1.case.ts`; `corpus/`: `assert-language-corpus.ts`, `chinese-content-budgets.test.ts`, `chinese.test.ts`, `french.test.ts`, `hindi-a1-form.test.ts`, `italian.test.ts`, `japanese.test.ts`, `latin.test.ts`, `marathi-a1-form.test.ts`, `marathi-a1-message.test.ts`; `corpus/bengali/`: `adds-bengali-a2-connected-composition-with-no-copyable-model-5b2d6efa.case.ts`, `builds-bengali-s-first-a1-controlled-question-without-a-visible-model-16585a1c.case.ts`, `completes-bengali-a1-with-a-genuine-timed-writing-paper-16600a1c.case.ts`, `pins-bengali-continuity-57bfe55c.case.ts`, `pins-bengali-modality-57ec8ebf.case.ts`, `pins-bengali-s-pre-a1-writing-ladder-04a238d0.case.ts`; `corpus/german/`: `pins-german-continuity-863412f2.case.ts`, `pins-german-lesson-content-budgets-652f5261.case.ts`, `pins-german-modality-27b0a2ff.case.ts`; `corpus/hindi/`: `exam-a1.test.ts`, `ownership.test.ts`, `script-order.test.ts`, `track.test.ts`, `writing-ramp.test.ts`; `corpus/marathi/*` (all 8 importers)

#### B10 remaining corpus cases and entrypoints (part b) (36 files)

`corpus/marwadi/*` (all 9 importers); `corpus/`: `persian.test.ts`, `portuguese.test.ts`, `russian.test.ts`, `spanish.test.ts`; `corpus/tamil/*` (all 10 importers); `corpus/telugu/*` (all 7 importers); `corpus/urdu/`: `adds-urdu-a2-connected-composition-without-a-copyable-model-a21c0de2.case.ts`, `builds-urdu-s-first-a1-controlled-question-without-a-visible-model-71d33f4a.case.ts`, `completes-urdu-a1-with-a-genuine-timed-writing-paper-c2d9a41e.case.ts`, `pins-urdu-continuity-f6b56204.case.ts`, `pins-urdu-lesson-content-budgets-9246b5d4.case.ts`, `pins-urdu-modality-46a0dd7c.case.ts`

#### B11 figure targets (32 files)

`figure-targets/*` (all 32 importers)

#### B12a evidence and pin owners (40 files)

`integration-track-evidence/`: `japanese.evidence.ts`, `persian-urdu.evidence.ts`, `spanish.evidence.ts`; `script-inventories/`: `arabic.evidence.ts`, `bengali.evidence.ts`, `devanagari-marks.evidence.ts`, `devanagari.evidence.ts`, `gujarati.evidence.ts`, `gurmukhi.evidence.ts`, `helpers.ts`, `japanese.evidence.ts`, `kannada.evidence.ts`, `latin.evidence.ts`, `malayalam.evidence.ts`, `perso-arabic.evidence.ts`, `tamil-inventory-evidence.ts`; `script-inventories/tamil/letters/`: `0010-U-B85.evidence.ts` through `0240-U-BB4.evidence.ts` in sorted order (24)

#### B12b evidence and pin owners (14 files)

`script-inventories/tamil/letters/`: `0250-U-BB1.evidence.ts`, `0260-U-BB7.evidence.ts`, `0270-U-BB8.evidence.ts`; `script-inventories/tamil/marks/*` (all 9 importers); `script-inventories/`: `telugu.evidence.ts`, `urdu-nastaliq.evidence.ts`

### Phase C: the runner swap (last)

One PR: `harness.ts` re-exports test-bootstrap; add `tests/resolve-ts.mjs`,
`tests/run.mjs` and the two-step cache setup of section 3; change `package.json`
scripts and lockfile (drop `vitest` and `@vitest/coverage-v8`, add the
`file:../test-bootstrap` dev dependency); update `BUILD`, `BUILD_windows`,
`local-deps` closure and the macOS workflow (it passes `--reporter=dot`);
delete `vitest.config.ts` and
`code/specs/data/vitest-legacy/code__packages__typescript__human-language-data.json`.
`npm run validate` names `vitest` too.

Node's coverage report lists only files that were loaded. The swap therefore
needs a check that every `src/*.ts` file (other than `index.ts`, excluded
today) appears in the report, or the 85% line gate becomes weaker than now.

**Phase C exit criterion:** the coverage gate lists every `src` file, and a
negative control proves that a file which was never loaded fails the gate.

## 9. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| Node type handling needs `import type` and explicit `type` modifiers | tests fail at load under `node --test` | type-check with `verbatimModuleSyntax` in A0 and fix findings |
| `resolve-ts.mjs` is a loader hook | B06b bans hooks that swap modules; this one only maps `.js` to `.ts` and is the repo's existing pattern | keep it byte-identical to the other packages' copy |
| Coverage counts differ between Vitest's V8 provider and Node's | gate moves without a code change | measure both on the same commit before Phase C |
| Corpus suite runs longer or uses more memory | macOS lane overruns | run the macOS full workflow on the Phase C branch |
| Async child ordering changes during refactor | hung or orphaned children | keep the three existing ordering tests, ported first |
| `existsSync` to `statOrUndefined` | new failures on `EACCES` | per-site review and test |
| Interim bridges become permanent | no attenuation | recorded in the manifest and CHANGELOG; tracked on the TS-lane issue |
| Corpus content lands while slices are open | conflicts and new `vitest` imports | lint in Phase B that new test files import the harness |

## 10. Decisions (coordinator, 2026-12-26)

| # | Question | Decision |
|---|---|---|
| Q1 | D21a cannot grant an interpreter. Keep the Python readers? | Keep them, as a recorded exception to D21a §5.7, behind a closed port with exactly five readers, each with a fixed script path. No free-form argv, no interpreter path from input. Replacement: #23053. Section 4.1. |
| Q2 | Allow a temporary facade binding the node adapters to today's names? | Yes, with conditions: one module at the application boundary, never library code; every bound name on a shrink-only list that a test checks; recorded as a rule-17 migration gap; removing it is the exit criterion of Phase A. The list is also checked against the base ref in CI, with the in-test pin kept as an early warning. Section 5.1. |
| Q3 | Synchronous ports now, or async? | Synchronous now. Async is a later change tied to D21a. Section 4. |
| Q4 | Who approves the manifest additions? | A0 corrects `required_capabilities.json` to declare what the code already does, with narrow write targets. The A0 PR body calls it out; it does not wait for approval. Section 6. |
| Q5 | Deadlines for the three readers without one? | Yes, in a separate behaviour-change PR after A1, from measured runtimes on all three OSes with a 5 times margin. Section 8. |
| Q6 | Harness shim, or one import swap? | Harness. It may only re-export; it must not patch or wrap globals. Section 8, Phase B. |

## Appendix: host call sites in `src/`

Line numbers at `83583e9774e`.

**fs**: 269 sites in 30 files
- `shard-cli.ts` (37): 753, 827, 829, 1262, 1266, 1268, 1273, 1281, 1283, 1285, 1289, 1293, 1315, 1317, 1321, 1341, 1343, 1345, 1349, 1353, 1463, 1465, 1475, 1490, 1492, 1500, 1510, 1516, 1535, 1545, 1593, 1646, 2067, 2070, 2073, 2076, 2213
- `loader.ts` (29): 130, 357, 445, 497, 532, 649, 650, 651, 655, 658, 704, 751, 772, 774, 862, 966, 990, 1134, 1136, 1176, 1178, 1462, 1464, 1516, 1517, 1521, 1525, 1545, 1546
- `modality-cli.ts` (23): 88, 222, 231, 251, 257, 258, 268, 274, 286, 299, 301, 332, 364, 372, 373, 383, 393, 396, 400, 412, 419, 431, 444
- `book-cli.ts` (21): 168, 334, 366, 370, 376, 384, 385, 407, 676, 683, 839, 885, 895, 908, 909, 923, 1007, 1022, 1026, 1027
- `lesson-cache.ts` (20): 316, 330, 452, 504, 561, 567, 571, 572, 574, 647, 664, 668, 711, 714, 775, 776, 787, 796, 814, 827
- `generated-hash-shards.ts` (17): 92, 116, 120, 126, 190, 196, 202, 499, 513, 883, 890, 892, 1197, 1200, 1223, 1229, 1240
- `script-owner-evidence.ts` (11): 64, 83, 87, 91, 142, 148, 163, 171, 198, 234, 301
- `figure-cli.ts` (10): 227, 228, 232, 239, 243, 244, 254, 256, 258
- `doc-shard-cli.ts` (10): 802, 865, 866, 928, 936, 945, 963, 966, 1067, 1096
- `book-generation-shards.ts` (9): 72, 90, 94, 100, 478, 482, 565, 573, 582
- `script-owner-declarations.ts` (9): 50, 74, 78, 84, 186, 201, 256, 305, 330
- `sound-tag-shards.ts` (7): 44, 90, 94, 100, 228, 263, 280
- `exam-inventory-shards.ts` (7): 35, 60, 64, 68, 178, 207, 227
- `reading-reach-floor-shards.ts` (7): 85, 103, 107, 113, 258, 285, 293
- `curriculum-membership-shards.ts` (6): 51, 69, 73, 79, 173, 203
- `modality-shards.ts` (6): 89, 186, 190, 194, 552, 581
- `assessment-artifact-cli.ts` (5): 30, 81, 82, 136, 147
- `doc-shard.ts` (5): 331, 401, 446, 462, 488
- `shard.ts` (5): 176, 300, 348, 501, 595
- `assessment-artifacts.ts` (4): 180, 191, 195, 426
- `spanish-a1-mock-audit-cli.ts` (4): 470, 510, 644, 647
- `narration-cli.ts` (4): 450, 451, 454, 455
- `assessment-paper-omissions.ts` (3): 60, 61, 122
- `mock-stem-coverage.ts` (2): 372, 373
- `assessment-prerequisites.ts` (2): 17, 21
- `root-slug-splits-cli.ts` (2): 30, 108
- `track-progress-cli.ts` (1): 147
- `mock-book-prerequisites.ts` (1): 70
- `gentle-ramp-retirement.ts` (1): 14
- `equivalents.ts` (1): 110

**child_process**: 5 sites in 5 files
- `curriculum-membership-shards.ts` (1): 298
- `generated-hash-shards.ts` (1): 792
- `book-generation-shards.ts` (1): 602
- `modality-owner-read.ts` (1): 21
- `mock-evidence-read.ts` (1): 18

**timers**: 2 sites in 1 files
- `modality-owner-read.ts` (2): 27, 49

**clock**: 1 sites in 1 files
- `lesson-cache.ts` (1): 818

**randomness**: 1 sites in 1 files
- `lesson-cache.ts` (1): 757

**stdout**: 25 sites in 16 files
- `cli.ts` (4): 29, 32, 35, 37
- `doc-shard-cli.ts` (3): 995, 1015, 1020
- `report-cli.ts` (2): 63, 75
- `shard-cli.ts` (2): 2090, 2097
- `book-cli.ts` (2): 924, 1023
- `root-slug-splits-cli.ts` (2): 109, 116
- `plan-cli.ts` (1): 252
- `spanish-a1-mock-audit-cli.ts` (1): 639
- `modality-cli.ts` (1): 480
- `figure-cli.ts` (1): 229
- `assessment-artifact-cli.ts` (1): 171
- `narration-cli.ts` (1): 465
- `track-progress-cli.ts` (1): 169
- `mock-stem-coverage-cli.ts` (1): 28
- `gentle-ramp-cli.ts` (1): 61
- `reading-reach-cli.ts` (1): 37

**stderr**: 57 sites in 16 files
- `doc-shard-cli.ts` (10): 979, 983, 987, 992, 1004, 1028, 1036, 1051, 1069, 1100
- `shard-cli.ts` (9): 2027, 2031, 2035, 2046, 2103, 2161, 2190, 2234, 2251
- `modality-cli.ts` (5): 455, 500, 503, 541, 544
- `figure-cli.ts` (5): 217, 234, 240, 246, 262
- `book-cli.ts` (5): 943, 952, 968, 988, 1030
- `plan-cli.ts` (4): 89, 108, 151, 216
- `narration-cli.ts` (4): 411, 418, 432, 458
- `track-progress-cli.ts` (3): 180, 194, 208
- `report-cli.ts` (2): 56, 70
- `spanish-a1-mock-audit-cli.ts` (2): 632, 648
- `gentle-ramp-snapshot-cli.ts` (2): 21, 49
- `gentle-ramp-cli.ts` (2): 40, 58
- `assessment-artifact-cli.ts` (1): 172
- `mock-stem-coverage-cli.ts` (1): 34
- `cli.ts` (1): 45
- `root-slug-splits-cli.ts` (1): 151

**argv**: 54 sites in 18 files
- `plan-cli.ts` (4): 84, 103, 261
- `modality-cli.ts` (4): 449, 514, 549
- `track-progress-cli.ts` (4): 189, 203, 216, 217
- `report-cli.ts` (3): 51, 190
- `spanish-a1-mock-audit-cli.ts` (3): 621, 654
- `figure-cli.ts` (3): 212, 270
- `doc-shard-cli.ts` (3): 972, 1110
- `assessment-artifact-cli.ts` (3): 164, 222
- `shard-cli.ts` (3): 2020, 2262, 2263
- `gentle-ramp-snapshot-cli.ts` (3): 17, 54
- `narration-cli.ts` (3): 406, 471, 472
- `mock-stem-coverage-cli.ts` (3): 26, 65
- `gentle-ramp-cli.ts` (3): 35, 69
- `book-cli.ts` (3): 934, 1040, 1041
- `reading-reach-cli.ts` (3): 28, 45
- `script-owner-evidence-cli.ts` (2): 19, 20
- `cli.ts` (2): 42, 43
- `root-slug-splits-cli.ts` (2): 147, 148

**exitCode**: 20 sites in 18 files
- `cli.ts` (2): 46, 48
- `root-slug-splits-cli.ts` (2): 149, 152
- `script-owner-evidence-cli.ts` (1): 20
- `plan-cli.ts` (1): 262
- `report-cli.ts` (1): 191
- `spanish-a1-mock-audit-cli.ts` (1): 655
- `modality-cli.ts` (1): 550
- `figure-cli.ts` (1): 271
- `doc-shard-cli.ts` (1): 1111
- `assessment-artifact-cli.ts` (1): 223
- `shard-cli.ts` (1): 2265
- `gentle-ramp-snapshot-cli.ts` (1): 55
- `narration-cli.ts` (1): 474
- `track-progress-cli.ts` (1): 219
- `mock-stem-coverage-cli.ts` (1): 66
- `gentle-ramp-cli.ts` (1): 70
- `book-cli.ts` (1): 1043
- `reading-reach-cli.ts` (1): 46

**platform/uid/pid/versions**: 13 sites in 7 files
- `lesson-cache.ts` (6): 363, 369, 455, 456, 458, 757
- `narration-cache.ts` (2): 176, 179
- `curriculum-membership-shards.ts` (1): 296
- `generated-hash-shards.ts` (1): 791
- `book-generation-shards.ts` (1): 601
- `modality-owner-read.ts` (1): 19
- `mock-evidence-read.ts` (1): 17

**process.env**: 0 sites in 0 files

**network**: 0 sites in 0 files

