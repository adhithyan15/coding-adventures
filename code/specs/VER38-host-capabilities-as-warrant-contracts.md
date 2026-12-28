# VER38 — Host capabilities as Warrant contracts

| | |
|---|---|
| **Status** | Draft for owner review, 2026-12-23. Specification and contract files only: no implementation code lands with it. |
| **Activates** | [VER37](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md) §12.1 (draft, PR #22565, not on `main`), which deferred this spec (D19). |
| **Builds on** | [Spec 13](13-capability-security.md) (the category/action table), [VER00](VER00-verified-shipping-program.md) §8.6.4 (libraries take capabilities as arguments), [VER04z](VER04z-warrant-go-front-end.md) slices G4 and G5 (port declarations, Go emitter), CLAUDE.md rules 16–19. |
| **Serves** | KILN22 (draft, PR #22591): the lz77 pilot's unit action and Judge. |
| **Contracts** | [`contracts/host-report`](contracts/host-report/), [`host-tap-out`](contracts/host-tap-out/), [`host-text-read`](contracts/host-text-read/), [`host-entry-list`](contracts/host-entry-list/), [`host-test-run`](contracts/host-test-run/). |
| **What is checked** | All five files parse and type-check today. Their **port declarations do not**: the grammar has no construct for them yet, so they sit in comment lines as proposed syntax (§3). |

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. Intent and the owner's decisions

Code that can call `console.log`, `fs.readFileSync` or `spawnSync` can do anything the process can
do. This spec gives such code, instead, a small object that does one thing to one named set of
resources. The object's shape is declared once, in Warrant. Only the file that wires a program
touches the host.

| # | Decision (owner, 2026-12-23, verbatim) | Where |
|---|---|---|
| H1 | "We shouldn't be calling things like console.log. I believe we had talked about wrapping all the things and putting things behind an interface so that we do not be calling things like console.log and others" | §2, §8 |
| H2 | "Move those things to Warrant as well" | §3, §5 |
| H3 | "I want to eventually retire required_capabilities.json but for historical reasons we need it here. But in the future, you would import file::env into Warrant or have Warrant files specifically for that so that the interface you get injected for accessing the file system and others is very narrow and you cannot do anything outside of that." (D19) | §4, §7 |
| H4 | "test/bootstrap should not be talking to things like console directly. Instead, we can use a wrapper interfaces to call into them. And you can add interfaces for it through Warrant" | §9.3, §9.4 |
| H5 | "make sure you are using CLI builder to build the test/bootstrap CLI. And move things like calling unit test to be plugins. If no source code changes, we shouldn't be running unit tests. All of these should be Kiln plugins or something like that." (P23) | §9.2, §9.4 |
| H6 | P26, answering this draft's questions: "No factory" (should host ports have a factory port?), "Keep the JSON until a check exists" (what stops a pull request widening a grant?), and "Empty environment everywhere" (should test files see the user's environment?) | §3.3, §7.2, §9.4 |
| H7 | "test-bootstrap can be its own package. And the test-bootstrap-cli should be a separate package. And then we can a cli-builder-test program that performs the tests for cli-builder." (P24) | §6.2, §9.4, §9.6 |
| H8 | "directed-graph-test-cli for example is how I would name it. The same goes for CLI builder and others. And we probably would have to model things through Warrant as well and then check them in as well. And we probably have to get all of those to meet VER backlog" (P25) | §9.6 |
| H9 | P28, answering this draft's questions: "Inject a pathKind function" (how does `cli-builder` check `file` and `directory` arguments?), "*.host.* files for now" (where do real adapters live?), and "Keep them in host files" (do `node:test` and `async_hooks` get Warrant ports?) | §2, §9.3, §9.5 |

P24 and P25 also settle, as the coordinator recorded them: `test-bootstrap` has no dependencies;
the CLI's runtime closure (`cli-builder`, `directed-graph`, `state-machine`) is tested from outside,
so the test runner never tests its own dependencies; `cli-builder` leaves vitest for
`test-bootstrap`; and the test programs are `code/programs/typescript/<pkg>-test-cli` (P25's name,
in place of P24's `cli-builder-test`), with no dependency on `cli-builder` or `test-bootstrap-cli`.

P23 also settles, as the coordinator recorded it: the CLI is rebuilt on `typescript/cli-builder` in
a separate composition package `typescript/test-bootstrap-cli`; running and judging unit tests is a
Kiln npm-plugin action whose Go Judge is the one canonical judge; lz77's hand-written
`coverage_gate.mjs` is retired; skipping unchanged tests is KILN22 slice 6.

## 2. Four kinds of code

```text
   core                 port (interface)            adapter                  host
   pure logic    --->   declared in Warrant   <---  implements the port ---> node:fs, os/exec,
   returns values       host-*-contracts            holds the grant          console, stdout
        ^                                                ^
        +---------------- host file (the composer) ------+
                          builds adapters, passes them to the core,
                          turns the returned value into an exit status
```

| Kind | May touch the host | Receives ports | Declares a port |
|---|---|---|---|
| **Core** (libraries, gate logic, Kiln `Pack`) | no | as parameters | no |
| **Port package** `host-<name>-contracts` | no | | it *is* the declaration |
| **Host file** (adapters and wiring) | yes | builds them | no |
| **Ordinary contract** (VER37) | no | no | no (W3709) |

A **host file** is named `*.host.ts`, `*.host.mts`, `*.host.mjs`, `*.host.js`, or in Go `host.go`
or `*_host.go`. The name is the whole rule, as with VER37's package roles: there is no list to
merge-conflict on. A file that is not a host file MUST NOT import one.

**Real adapters live in host files for now** (H9), and host files are the only files the source
scan lets touch the platform. When two programs need the same adapter, it moves to
`host-<name>-node-implementation`, imported by `*-composition` packages (D16).

An implementation package that needs authority exports a factory function whose parameters are
host ports and whose result is the factory its ordinary contract declares (VER37 D17), for example
`createNoteStoreFactory({ reader }): NoteStoreFactory`. The ordinary contract never names a host
port, so a memory implementation of it needs none.

## 3. Writing a host contract in Warrant

### 3.1 The current grammar cannot express it

`code/grammars/warrant/` has declarations for models, errors, operations, examples, claims,
assumptions, labels, inputs and bounds; the hand-written v1 parser adds `record` and `variant`.
There is no grouping of operations into an interface, no grant, and no way to say which authority an
operation needs. VER37 §3.2 *sketches* `port` and VER04z G4 *plans* it, with "the capability each
operation needs". Neither is implemented.

### 3.2 The smallest addition

This is G4's `port` with one marker and three rows. All new words are contextual, not reserved.

```ebnf
port_declaration = [ "host" ] "port" NAME NEWLINE INDENT { grant_row } { port_op } DEDENT ;
grant_row  = "grant" NAME COLON grant_kind NEWLINE ;
grant_kind = "exact_files" | "exact_dirs" | "exact_names" | "stream" | "fixed_program" ;
port_op    = "op" NAME "(" [ parameters ] ")" ARROW type [ "async" ] NEWLINE
             INDENT authority_row { errors_row | promise_row } DEDENT ;
authority_row = "needs" ( CATEGORY "." ACTION "(" NAME ")" | "none" ) NEWLINE
              | "attenuates" NAME NEWLINE ;
type       = ... | "Key" "<" NAME ">" | "Unit" | "Text" ;
```

`Key<files>` is an opaque name for one member of the grant `files`. `errors`, `promise` and
`async` mean what VER37 §3.2–§3.3 say, including that silence is UNSPECIFIED. The header becomes
`warrant <name> v2 profile interface` once VER37 slice W1 lands.

### 3.3 Checker rules

W3709 is **narrowed**, not removed. In an ordinary contract, capability rows (`grant`, `needs`,
`attenuates`), `Key<…>`, `host port`, references to a host port type, path literals and host names
are all still refused. In a host contract, the first five are allowed. **Path literals, host names
and concrete targets stay refused everywhere**: targets are bound by composers, never written in a
contract.

| Code | Rule for a document with a `host port` |
|---|---|
| W3710 | It lives at `contracts/host-<name>/host-<name>.warrant`, holds exactly one `host port` and no ordinary `port`. A document under `host-*` without one is refused. |
| W3711 | Every operation has exactly one `needs` or `attenuates` row. A `needs` category and action is one of Spec 13's pairs. |
| W3712 | Every grant named by a row is declared, and every grant is used. |
| W3713 | No parameter names a resource by value: a parameter is a `Key<g>`, a list of them, a bounded integer, a fieldless variant, or `Text`/`Option<Text>` payload on an operation whose grant is a `stream`, or an `EntryName` (one path component, with its refusal rows) on an `attenuates` operation over `exact_dirs`. There is no `Path`, `Command`, `Url` or argument list. |
| W3714 | An `attenuates` operation returns the same port and cannot name anything outside the parent's grant. |
| W3715 | No result contains a grant's target (a native path, a descriptor, a program). |
| W3716 | An operation over a `fixed_program` grant takes no `Text`. |
| W3717 | A `host port` has **no** factory port (H6, an exception to W3708); declaring one is refused. A factory would have to accept native paths, which is the authority the contract withholds. Each adapter has a `bind` function, and only a host file calls it. |
| W3718 | Error variants carry no fields (stricter than W3703). |

### 3.4 What is checkable today

Each file has two parts:

- lines starting `--|`: the port in the proposed syntax. **No Warrant checker reads them.**
- an ordinary `v1` document: the same operations as bodiless `op` lines, the real `error` enum,
  limits as `model default constants`, and examples and claims for the rules that are pure
  (which characters are escaped, which names are refused).

The `v1` part uses stand-ins, which the drift check (§6) applies mechanically: `Text`, `Key<g>`
and `EntryName` are written `Bytes`; `Unit` and "a narrowed port" are written `Bool`. `async`,
`needs`, `attenuates`, `promise` and `errors` have no `v1` form. This keeps the files valid for the
sweep that reads every `contracts/<c>/<c>.warrant`. When G4 lands, the `--|` prefix is removed and
the stand-ins are deleted, in one commit per file.

## 4. Narrowness, attenuation and sealing

### 4.1 Scope is bound at composition

A grant is a finite table, built in a host file: key to exact file, key to exact directory, set of
variable names, one output stream, one fully fixed program invocation. The contract says what
*kind* of table; the host file says what is *in* it. There are no globs or prefixes in a grant.

When the set of files is only known by looking (every `.ts` file under `src/`), the host file does
it in two steps: a core function walks an `EntryList` and returns the names; the host file then
builds a `TextReader` over exactly those files. The reader never gets "everything under `src/`".

### 4.2 Why there is no path traversal

- No operation takes a path. A key is **looked up**, never joined, resolved or normalised.
- `EntryList.open` takes one component, refuses `""`, `.`, `..`, separators and NUL, and refuses
  anything whose own kind (`lstat`) is not a directory.
- Symlinks are reported as `Symlink` and never followed.

**Residual.** Node has no `openat`, so its adapters work on paths internally: a process that can
swap a directory for a link between the check and the open can redirect a read. The adapters MUST
open the final file with no-follow where the platform has it and compare the opened file's identity
with the checked one. A Go adapter SHOULD use a rooted directory handle where the toolchain offers
one. Gates run on a private checkout, where nothing else writes.

### 4.3 Sealing

An adapter MUST be a frozen object whose table lives in a closure (Go: unexported fields); it
exposes the contract's operations and nothing that returns the table, a path or its parent
(VER00 §8.6.4). Narrowed ports share the parent's budgets and copy its entries; they cannot be
widened. A core can build its own object with the same shape, and that is harmless: it is a fake,
with no authority unless the core already has host access, which §8 is for.

**Residual.** Core and adapter share one JavaScript realm. Code that patches `Map.prototype.get`
or `Object.freeze` before the adapter is built can observe or subvert it. Nothing here freezes
built-ins.

### 4.4 Narrowing before delegating (CLAUDE.md rule 18)

`narrow` (files, tests), `open` (directories) and `limited` (output lines) return a port with less.
A core that passes a port on SHOULD pass the narrowed one:

```ts
const sources = reader.narrow(plan.sourceKeys);   // not the whole reader
checkComments(sources, report.limited(100));
```

## 5. The first host contracts

| Contract | Operations | Authority | Error codes |
|---|---|---|---|
| `host-report` | `info`, `problem`, `limited` | `stdout.write` | `WRITE_FAILED`, `INVALID_LIMIT` |
| `host-tap-out` | `header`, `plan`, `ok`, `not_ok`, `bail` | `stdout.write` | `WRITE_FAILED` |
| `host-text-read` | `read`, `names`, `narrow` | `fs.read` | `NOT_GRANTED`, `NOT_FOUND`, `NOT_REGULAR_FILE`, `TOO_LARGE`, `NOT_UTF8`, `READ_FAILED` |
| `host-entry-list` | `list`, `open` | `fs.list` | `NOT_GRANTED`, `NOT_FOUND`, `NOT_A_DIRECTORY`, `INVALID_NAME`, `TOO_MANY_ENTRIES`, `LIST_FAILED` |
| `host-test-run` | `run`, `narrow` | `proc.exec` of one fixed program, `fs.read` | `NOT_GRANTED`, `NO_FILES`, `NOT_FOUND`, `START_FAILED`, `TIMED_OUT`, `OUTPUT_LIMIT_EXCEEDED`, `KILLED`, `RESULT_UNREADABLE`, `NOT_RUN` |

Escaping, limits and exact text are stated in each file and its README.

**Why TAP has its own port.** `host-report` puts a fixed prefix on every line so that nothing
reported can be read as TAP, a test marker or a workflow command. TAP needs exactly the lines that
rule forbids. A "raw line" operation on either port would undo both, so `host-tap-out` takes typed
records and the adapter writes the text.

**Exit status: no port.** An entry's core *returns* a status; the host file assigns it to
`process.exitCode` (Go: passes it to `os.Exit` in `main`). A port would let deep code end the
program, skipping checks that follow. Observed need: `process.exit(0)` half way through a test file
makes Node report success (KILN22 §4.2), and `process.exit` straight after `stdout.write` can cut
piped output.

**Arguments: no port.** `argv` is a value given once to the program. The host file passes it to the
core as a list of strings. Reading it again, or anything else, is not possible through a list.

**Refused: a general process port.** There is no `spawn(program, args)`. A program that needs
another fixed process gets another contract like `host-test-run`. Kiln's core does run arbitrary
argv from plugin fragments (KILN22 §3.2); that is the engine's own host code, traced, and is never
injected into a `Pack`.

**Later, no files yet:** `host-env` (read named variables) and `host-clock`. Nothing needs either
now: the sabotage mode is injected by preload (§9.3), and `TF_CORPUS` is read by the host file only
to decide what to grant.

## 6. Mirrors and drift, until the emitter exists

### 6.1 Where a mirror lives

```text
code/packages/typescript/host-<name>-contracts/src/port.ts     interface, error codes, limits
code/packages/go/host-<name>-contracts/port.go                 the same, in Go
```

Mirrors are hand-written and contain no behaviour beyond the generated-style error class. Test
kits (`host-<name>-test-kit`, in-memory fakes) and conformance suites are written when the first
core needs them, follow VER37's roles, and **run on `test-bootstrap`**.

**The test runner's closure takes in-package mirrors** (P27, which the coordinator derived from
H7). `test-bootstrap`, `pbt`, `fuzz`, `test-bootstrap-cli` and everything in its dependency closure
MUST NOT depend on any `*-contracts` package, **not even type-only or as a `devDependency`**: the
runner would then depend on something it is used to test. Such a package keeps its own copy of the
interfaces it needs in `src/host-ports.ts`. Each mirrored interface there is preceded by the name of
its contract (`warrant: host-tap-out`) and that file's `warrant-sha256:`. `test-bootstrap` mirrors
`host-tap-out` and `host-report`; `test-bootstrap-cli` mirrors what its host file binds. TypeScript
types are structural, so one adapter serves both a mirror and the `*-contracts` interface.

### 6.2 The drift check

`code/scripts/check_host_contract_drift.py`, a required CI step on **every** pull request,
independent of build selection (as VER37 slice G0). It finds contracts and mirrors by path, with no
list, and fails closed. A mirror is a `port.ts` or `port.go` of a `host-*-contracts` package, **or a
`src/host-ports.ts` inside any package**, and every check below applies to both. A package on the
closure list above that depends on a `*-contracts` package also fails.

1. **Inside the `.warrant`:** the `--|` port and the `v1` part agree on operations, parameter names
   and types (through §3.4's stand-ins), results and error cases, in order.
2. **Port to mirror, both directions:** operation and parameter names, order, types, sync or
   async, error codes and ordinals, and every `default_*` constant. `port.ts` and `port.go` are
   restricted to one declaration per line in a fixed form; a construct the script does not
   recognise is a failure, not a skip.
3. **A digest:** each mirror's header carries `warrant-sha256:` of its `.warrant`. Any edit to the
   contract, including prose about escaping or limits that step 2 cannot see, forces the mirror to
   be revisited.
4. A contract without a mirror in a language that imports it, or a mirror without a contract, fails.

| Warrant | TypeScript | Go |
|---|---|---|
| `Text`, `Key<g>`, `EntryName` | `string` | `string`, `Key` |
| `Unit` | `void` | (only `error`) |
| `Result<T, E>` | returns `T`, throws `E` | `(T, error)` |
| `async` | `Promise<T>` | `ctx context.Context` first parameter |
| `List<T>`, `Option<T>` | `readonly T[]`, `T \| null` | `[]T`, `(T, bool, error)` |
| `U8`..`U32`, `U64` | `number`, `bigint` | `uint8`..`uint64` |
| `Bytes` | `Uint8Array` | `[]byte` |

The script proves the *shape* agrees. It proves nothing about behaviour: escaping and refusals are
tested by shared vectors run against each adapter.

### 6.3 Replacement by generated code

When VER37 slice T2 (TypeScript) or VER04z G5 (Go) lands: generate into the same directory; the
drift check for that package becomes VER37's byte comparison; delete the hand-written file and its
digest. A generated interface that differs from the mirror is a reviewed change, not a silent one.

## 7. `required_capabilities.json`

### 7.1 During the transition

The manifest stays the grant record (H3, VER04z §1). A check, in the same CI step, compares it with
the host files both ways:

- the **ports a package wires** are the `host-*-contracts` packages, or the mirrored interfaces of
  its `src/host-ports.ts`, that its host files import (`import type`, or a JSDoc `import()`);
- **every wired port has its pairs declared**, and **every declared pair has a wired port** or a
  direct host import in a host file that needs it.

| Port | Manifest pairs | Target |
|---|---|---|
| `host-report`, `host-tap-out` | `stdout:write` | `*` |
| `host-text-read` | `fs:read` | each granted file |
| `host-entry-list` | `fs:list` | each granted directory |
| `host-test-run` | `proc:exec`, `fs:read`; `fs:create`, `fs:write`, `fs:delete` for report files | the runner; the test files; one scratch directory |

Targets chosen at run time (files named on a command line) are declared as the narrowest glob that
covers them, with a justification. The check compares categories and actions; it cannot prove that
a target built at run time matches. Today's manifests declare the *library*; a package with host
files declares what those files need and says so.

Negative controls: add an unused `fs:write` row; wire a reader with no `fs:read` row; each fails.

### 7.2 Retiring the file

**The precondition (H6).** `required_capabilities.json` stays until a **required check, built from
the base commit** (as KILN22 §5.1 builds its judge), refuses any grant wider than base's: a
category, action or target of the head that base's grants do not cover. A pull request can then
neither widen a grant nor edit the check that would notice. The file is retired only after that
check is required. How a deliberate widening is admitted belongs to that check's design, which is
not in this spec.

1. **Both (now).** Hand-written rows, hand-written mirrors, two-way check.
2. **Generated ports.** G5 emits interfaces and scoped wrappers, and cross-checks `needs` rows
   against the manifest, as VER04z G5 already plans.
3. **Declared bindings.** A host file's grants become data (a binding declaration per composer:
   port, keys, targets). The manifest is generated from the bindings, committed and drift-checked.
4. **Removal.** Only once the check above is required and compares bindings with base's: the
   analyzer and the runtime guards read the bindings, and the file is deleted.

## 8. Enforcement, in layers

No layer is enough alone (CLAUDE.md rule 19). Each states what it misses.

| Layer | Check | Cannot catch |
|---|---|---|
| **1. Source scan** | In every file that is not a host file or a test, over parsed tokens (not raw text): no `console`, `process`, `globalThis`/`window` member access to them, `require`, `eval`, `Function`, `fetch`, `Date.now`, `new Date()`, `Math.random`, `performance`; no import of any Node built-in, with or without `node:` (`"fs"` as well as `"node:fs"`), so `fs`, `child_process` and `path` are all out; `import()` needs a literal. Go: no import of `os`, `os/exec`, `io/ioutil`, `net/…`, `net/http`, `syscall`, `unsafe`, `plugin`, `math/rand`, `crypto/rand`, `log`; no `fmt.Print*`, `fmt.Scan*`, `print`, `println`, `time.Now/Since/Until/Sleep`. `fmt.Fprintf` to an injected writer is fine. | computed access (`globalThis["pro" + "cess"]`), aliasing a global through an `unknown` value, a dependency that does the host call |
| **2. Types** | Core `tsconfig` has `"types": []` and no DOM lib, so `process`, `console` and `node:` do not type-check. | casts, plain JavaScript, `// @ts-ignore` (itself refused in `src/`) |
| **3. Capability analyzer and manifest** | §7.1; the analyzer runs on source and on dependencies. | dynamic targets; anything it cannot resolve, which is not a clean pass |
| **4. Runtime** | Run tests with Node's permission model or under KILN04's tracer, granting only what the manifest says. | reads inside an allowed directory; platforms without the tracer |
| **5. Fakes** | Cores are unit-tested with in-memory fakes only, so a core that needs the real host cannot pass. | paths no test runs |

**Host files** are exempt from layer 1. In exchange they hold no verdicts or parsing: they build
grants, call one core function and apply its result. Review enforces that; nothing mechanical does.

**Ratchet.** As VER37 §10: no baseline file; the scan runs at head and at the merge base and fails
if any `(package, rule, file)` count rises. New packages start at zero.

**Negative controls**, each a fixture that must fail: every banned word in a core file;
`globalThis.process?.env` (the interim scan in `test-bootstrap/tests/host-free.test.ts` matches
`process.` and so misses the `process?.env` in `pbt.ts` today); bare `"fs"`; a core importing a
host file; and, as the positive control, the same text in a comment or string must pass.

**The judge.** Host contract packages, their `.warrant` files, the drift check and the scan decide
verdicts, so KILN22 §5.1's gate paths gain `code/specs/contracts/host-*/`,
`code/packages/{typescript,go}/host-*/`, the two scripts and `test-bootstrap-cli`.

## 9. Who uses this first

### 9.1 lz77

The library has no host capability and gains none. Its gate is not split into a TypeScript core:
P23 supersedes that plan.

### 9.2 The Kiln npm plugin's unit action, and the Go Judge

Running unit tests is a plugin action; the plugin is pure (KILN22 §3.2), so the *core* runs the
runner, and the Judge receives the result as `host-test-run`'s `TestRunResult`
`{status, tap, lcov}`. `host-test-run` therefore has two consumers: this Judge (Go) and
`test-bootstrap-cli` (TypeScript).

`coverage_gate.mjs` retires into the Judge:

| Its check today | In the Judge, through |
|---|---|
| `src/` holds only directories and regular `.ts` files, no links | a listing with kinds (`host-entry-list`) |
| no `node:coverage` or `@ts-` suppression comment | `host-text-read` |
| `src/index.ts` holds only comments and re-exports | `host-text-read` |
| the test files are exactly the declared ones | listing and the action's declaration |
| no stale report can satisfy the run | the runner's fresh scratch directory |
| failing run or unmet total | `TestRunResult.status` |
| no fail, cancel, skip or todo; passing names equal the declared names | strict parse of `TestRunResult.tap` |
| every source file present, at least 95% line and 95% branch each | strict parse of `TestRunResult.lcov` |

Each check keeps a negative control, now a fast Go test with fake ports. This needs a KILN22
amendment: `Judge` takes the `Reader` that `Claim` and `Expand` already get, plus a listing with
kinds, and reads `lcov`, not the printed table.

**The interim gap.** Until KILN22 slice 2's shadow job is required, lz77's `BUILD` uses Node's
built-in 95/95 thresholds alone. Those pass on an empty report, apply to the total rather than each
file, and do not notice a skipped test or `process.exit(0)`. The pull request that removes the gate
MUST say so (P23). Skipping unchanged tests is KILN22 slice 6, not this spec.

**Go mapping.** The plugin imports `code/packages/go/host-*-contracts`; `kiln`'s `main` and
`*_host.go` files hold the adapters; the drift check of §6.2 covers `port.go`. Errors are one
`*Error{Code}` type per package with a fixed message per code.

### 9.3 The `test-bootstrap` library

**Starting point.** A parallel change (`claude/tb-never-pass-…`, at `467fbf6c4af`, not on `main`
when this was written) already injects a hand-written `HostReport {info(line), problem(line)}` into
`Suite.run` and replaces the `TF_SABOTAGE` variable with the `--import …/never-pass` preload. That
interface predates this spec: its `info` writes raw TAP lines, so it matches neither contract and
the drift check cannot tie it. It is the step before, not the end.

| Site (`src/`, at `467fbf6c4af`) | Today | Becomes |
|---|---|---|
| `src/host-ports.ts` `HostReport` | raw-line port | the in-package mirrors of `TapOut` and `Reporter` (§6.1); no package dependency |
| `harness.ts:128,140,191,210` (before that change, four `console.log` loops) | `report?.info(line)` with a raw TAP line | `TapOut.header/plan/ok/not_ok/bail`; `Summary.tapOutput` stays, rendered by the same pure function the adapter uses |
| `harness.ts:179` (was `console.error(err)`) | `report?.problem(stack)` | `Reporter.problem`, which escapes it to one line |
| `harness.ts` `silent` | suppresses the report | passing no ports; the option is removed |
| `sabotage.ts`, `never-pass.ts` | preload arms a one-shot | stays: an injected value, no port |
| `sabotage.ts` `node:async_hooks`; `runner.ts` `node:test` | the framework's backend | move behind host files (`*.host.ts`); no Warrant port; they stay confined to host files (H9) |
| `pbt.ts:477-479` | `globalThis.process?.env?.CI` | `options.isCi`, set by a preload like never-pass; the ambient read is deleted |

With no ports the library writes nothing and never defaults to a native backend (rule 17). TAP
stays byte-identical for legal test ids. `harness.ts` writes an **invalid** id raw into
`Bail out! invalid test id <id>`; an id holding a line feed can forge test points. `TapOut.bail`
escapes it.

### 9.4 `test-bootstrap-cli`

A new composition package, `code/packages/typescript/test-bootstrap-cli`, on
`typescript/cli-builder`, depending on `test-bootstrap`, which stays dependency-free (H7). The CLI
and its whole closure take host interfaces as in-package mirrors (§6.1), and are tested from outside
(§9.6). `test-bootstrap` no longer has a command line: `bin/cli.mjs` is gone, and
`src/cli_builder.ts` and `src/cli_spec.ts` (once a private copy of the parser) are empty modules.
[TF01b](TF01b-typescript-cli-runner.md) describes the command. The table below maps the old entry.

Three files: `cli.ts` (core: `plan(argv) → Plan`, `execute(plan, ports) → status`), `cli.host.ts`
(grants and adapters), and the spec object passed to `new Parser(spec, argv)`.

| `bin/cli.mjs` at `467fbf6c4af` | Operation | Port | Left in the host file |
|---|---|---|---|
| 2–6 | imports `fs`, `path`, `process`, `child_process`, `url` | | the adapters' imports |
| 19 | `process.argv` | none: a value to `plan` | `process.argv` |
| 24, 27, 67, 73, 121 | `console.error` usage and lookup errors | `Reporter.problem` | the stderr adapter |
| 29, 35, 41, 68, 74, 106, 122, 139, 144 | `process.exit` | none: returned status | one `process.exitCode =` |
| 34, 40 | help and version to stdout | none: returned as `document` | `process.stdout.write(document)` |
| 70, 114–116 | `path.resolve`, `process.cwd()` | none: building grants | yes |
| 72, 118 | `existsSync` | `TestRunner.run` / `TextReader.read` answer `NOT_FOUND` | no |
| 80 | preload URL for never-pass | `TestRunner.run(…, sabotage)` | the adapter adds `--import` |
| 88–99 | copies the whole environment, `process.execPath`, `spawnSync` | `TestRunner.run(files, seed, sabotage)` | the adapter: program, flags, cwd, an empty environment, limits |
| 101, 104 | child output to stdout and stderr | none: the runner adapter is built to echo | the echo |
| 110–115 | `__dirname`, `process.env.TF_CORPUS`, candidate paths | `TextReader` with up to four keys, tried in order | reads `TF_CORPUS` to build the grant |
| 125 | `readFileSync` of the corpus | `TextReader.read` | no |
| 129–137 | `suite.run` with inline report | `TapOut`, `Reporter` | the two adapters |
| 142–144 | fatal error handler | `Reporter.problem` | the handler |

Messages keep their text but gain the reporter's prefix. Node's `--test` expands globs in its
arguments, so the adapter refuses a granted path containing `* ? [ {` and passes absolute paths,
which also cannot be read as flags.

**The test files' environment is empty (H6),** in interactive runs as in the Kiln action. The
adapter builds it from nothing and copies no variable of the user's. There is **no way to opt back
in**: no flag, variable, configuration file or port parameter adds one, and a test that needs a
value receives it by injection, not from the environment.

- **Node needs no variable to start** on Linux. The adapter starts it by the absolute path fixed at
  composition (`process.execPath`), so `PATH` is not needed. Observed with Node 22.23.5 under
  `env -i`: `node --experimental-strip-types --test` runs, and the test process sees only
  `NODE_TEST_CONTEXT`, which Node itself sets for its children. `os.tmpdir()` falls back to `/tmp`
  and `os.homedir()` to the password database. So a test that spawns a program by bare name fails.
- **The Kiln action** gets the same: nothing inherited. It may hold the fixed values KILN00 §9.3
  and the rule define (KILN22 §4), which Kiln writes itself.
- **Windows is different, and unverified here.** libuv, under Node's `spawn`, copies certain
  system and user variables (`PATH`, `SYSTEMROOT`, `TEMP`, `USERNAME`, `USERPROFILE` and others)
  from the parent when the given environment lacks them. The adapter MUST therefore set each one
  itself: the operating system's own directories for `SYSTEMDRIVE`, `SYSTEMROOT` and `WINDIR`, the
  run's scratch directory or an empty value for the rest. A Windows test MUST show the result.
  macOS is also unverified.
- `--seed` and sabotage do not travel by environment. Today's `TF_SEED` is read by nothing and is
  dropped; a mode a test file needs arrives by `--import` preload, as never-pass does.

**Control:** put a marker variable in the parent environment; a test that lists `process.env` must
not see it.

**As built** (`test-bootstrap-cli` 0.1.0). Where this differs from the text above:

- The host file and `bin/cli.mjs` also link `bin/resolve-ts.mjs`, a resolve hook, because
  `cli-builder`, `state-machine` and `directed-graph` ship TypeScript sources. The hook is
  process-wide, but only in the CLI process: test files run in a child `node` that does not load it.
- The adapter does not refuse a list of pattern characters, as §9.4 says above: that missed
  `@(..)`, `+(..)`, `!(..)` and backslash escapes, so tests could silently not run. It allows only
  `A-Z a-z 0-9 . _ - @ + = , ~` and space in each part of the whole absolute path (on Windows also
  `\` and a leading drive letter), and a refusal is a usage error (exit 2).
- The exit status is the only verdict. Child output is untrusted (terminal escapes, `::` commands,
  forged TAP) and must not be parsed for a verdict.
- `--self-corpus` with test files is a usage error, and a set `TF_CORPUS` is the only corpus read.
- "The operating system's own directories" on Windows are read from the composer's `SYSTEMDRIVE`,
  `SYSTEMROOT` and `WINDIR` (as KILN22 §4 does); Node offers no other source. The rest are empty.
- `NODE_V8_COVERAGE`, which Node's `child_process` adds by itself, is set empty when the parent
  has it.
- The runner also refuses a path that is not `.js`, `.ts`, `.mjs`, `.mts`, `.cjs` or `.cts`, and
  `TF_CORPUS` must name a `.tfv` file, so that the manifest's read grants can be narrow.
- Errors carry no key, so `NOT_FOUND` with several files names all of them.
- A test run is limited to 10 minutes and 16 MiB of output; a stopped run's grandchildren are not
  killed. The text reader does not check the directories above a file for links.
- `test-bootstrap/src/cli_builder.ts` and `cli_spec.ts` remain as empty modules. The KILN22 shadow
  job builds `test-bootstrap` from base and reads lz77's declared outputs from head, so a pull
  request cannot remove a source file and its declared outputs together.
- The package's own tests are in its `tests/`, on `node:test` and `node:assert`. The outside test
  programs of §9.6 are for its runtime closure.

### 9.5 `cli-builder`

`cli-builder` reaches the file system in three files, although its manifest declares no
capabilities. It is in the runner's closure, so it depends on no contracts package: its composer
gives it values and functions.

| Site | Today | Becomes | Who supplies it |
|---|---|---|---|
| `src/spec-loader.ts:35,91` | `readFileSync` of a spec **path** | `SpecLoader` and `Parser` take the spec **text** (or the object, which `loadFromObject` and the object constructor already accept) | the composer's host file reads it (`host-text-read`, mirrored there) |
| `src/validate.ts:44,102-103` | `validateSpec(path)`; a `readFileSync` import | `validateSpec(text)`; the import goes | the composer |
| `src/positional-resolver.ts:41,156,180` | `statSync` for `file` and `directory` arguments | an injected `pathKind(path) -> file \| dir \| missing`; with none, `file` and `directory` arguments are refused (H9) | the composer |
| `package.json`, `vitest.config.ts`, `src/tests/*` | vitest | `test-bootstrap`, run from `cli-builder-test-cli` (§9.6) | |

Existing programs call the path form, so it is removed package by package under §8's ratchet;
`test-bootstrap-cli` passes its spec object and never uses it.

`pathKind` is a plain function, not a Warrant host port: it takes a path the user typed, which no
grant made in advance can hold (W3713). The composer implements it in a host file and declares the
file system access it needs in its own manifest.

### 9.6 Testing the runner's dependencies (H7, H8)

```text
code/programs/typescript/cli-builder-test-cli      ---> cli-builder      + test-bootstrap
code/programs/typescript/directed-graph-test-cli   ---> directed-graph   + test-bootstrap
code/programs/typescript/state-machine-test-cli    ---> state-machine    + test-bootstrap
                                                   never ---> cli-builder (as its own parser)
                                                   never ---> test-bootstrap-cli
```

Each program holds the tests of one package and a **minimal entry of its own**, a host file that
needs no argument parser. The two that do not test `cli-builder` MUST NOT depend on it at all;
`cli-builder-test-cli` depends on it only as the subject under test. The package under test keeps no
dependency on `test-bootstrap`, so nothing tests itself.

`cli-builder` **leaves vitest** for `test-bootstrap`, in the same move.

**Warrant contracts** for `state-machine`, `directed-graph` and `cli-builder`, under
`code/specs/contracts/<pkg>/` and committed, in the style of lz77, are **in progress** as separate
work. They are ordinary contracts, not host contracts: `cli-builder`'s takes spec text and no host
port (W3709). Each package then climbs the VER00 §3 ladder (E0–E5, bounds, benchmarks, a CWE
matrix, at least 95% line and branch).

## 10. Slices

| # | Slice | Acceptance | Negative control |
|---|---|---|---|
| S1 | This spec and the five contracts | the five files parse and check | — |
| S2 | TypeScript mirrors, drift check, §7.1 check | required CI step passes | a renamed operation, a changed constant and a prose-only contract edit each fail |
| S3 | `test-bootstrap` takes in-package mirrors of `TapOut` and `Reporter`; `pbt` takes `isCi` | TAP byte-identical on the corpus | a hostile test id forges nothing |
| S4 | `test-bootstrap-cli` on `cli-builder` | parity with today's CLI tests, except the empty environment | each §9.4 refusal; a marker variable is not seen |
| S4a | `cli-builder` takes text and `pathKind`, leaves vitest; the three `-test-cli` programs (§9.6) | the moved tests pass from outside; no `fs` import left in `cli-builder/src` | a closure package gaining a `*-contracts` dependency fails |
| S5 | Source scan and `types: []` | clean on the above | §8's fixtures |
| S6 | Go mirrors, Judge ports and moved checks (KILN22 slices 1–2) | every row of §9.2 | a planted case per row |
| S7 | G4 grammar with W3709–W3718; uncomment the ports | both front ends agree on fixtures | one failing fixture per code |
| S8 | Generated interfaces replace mirrors | drift is byte comparison | a hand edit fails |
| S9 | Base-built required check on grants (§7.2), then retire the manifest | required on every pull request | a widened target and an edited check each fail |

## 11. Limits

- A port limits what its holder asks for. It does not sandbox the process, the test code a runner
  runs, or a dependency that imports `fs` itself.
- One realm (§4.3); Node adapters are path-based (§4.2).
- Until S7, no Warrant tool reads a port declaration. Until S2, nothing ties anything to these
  files.
- `tap` and `lcov` are output of the code under test and can be forged by it; the judge's strict
  parsing and the sabotage run narrow that, and do not close it.

## 12. Open questions for the owner

None are open. P26 (H6) answered Q1, Q4 and Q5; P28 (H9) answered Q2, Q3 and Q7. Q6, whether
lz77 may have only Node's thresholds until the shadow job is required, is closed by P23 (H5): "until
the shadow job (slice 2) is required, lz77's BUILD uses Node's built-in 95/95 thresholds. The
interim gap is stated in the PR." (the coordinator's record of P23, §9.2).

### Where existing specs differ

Nothing here edits them.

- **VER37 W3709** refuses capability parameters in contracts: narrowed by §3.3. **W3708** requires
  factories: W3717 excepts host ports (H6).
- **KILN22** §3.2 `Judge` has no reader; §4.2 uses `TF_SABOTAGE`; §10 has lz77 gates that P23
  moves into the Judge.
- **TF01b** specifies the CLI inside `test-bootstrap` with zero dependencies: superseded by P23.
- **VER04z** G4 puts port declarations in `v1`/`v2` without naming syntax: §3.2 proposes it.
- **Spec 13** has no authority for exit or arguments; none is needed (§5).
