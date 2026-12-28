# KILN23 — Engine-emitted evidence records (amends KILN22)

**Status:** the decisions of §9 are **DECIDED (by the coordinator,
2026-12-28)**, and so are the amendments of §9.2, made from the Linux half of
the spike E0 ([results](KILN23-e0-results.md)). Nothing here is implemented.
**E0 is still open:** Windows and macOS are unproven, and no later step (§7)
may merge before they are.

Issue #23740, item 2 (and item 1, §8). Amends
[KILN22](KILN22-leaf-package-pilot.md) §5, §10.6 and §11 (slices 4b and 6).
It is due before slice 6.

## 1. The problem

KILN22 slice 4b has `Judge`, built from base, hold floors on property cases and
fuzz calls. The numbers it judges come from lines that **head's test code
prints**:

```text
kiln-evidence cases 1000 warrant claims > warrant claim x
```

A change can print any number. So the floors are advisory (D5 of slice 4b):
they stop a constant from being quietly lowered, and nothing else.

## 2. What is already built from base, and what that does not give

`pbt`, `fuzz` and `test-bootstrap` are built from the **base commit** (first
parent of the tested merge commit, KILN22 §5.1, P18), lz77's tests run against
those builds, and `dependency-outside-judge` refuses taking them from anywhere
else. That part of "who builds the engine" is done and does not change.

It does not help by itself, for two reasons:

1. The engines report nothing to the judge. The test reads the engine's result
   (or its own counters) and prints what it likes.
2. The engine runs in **the same Node process and realm** as head's test files
   and `src/`. Anything the engine can write, code in that process can try to
   write too.

## 3. The design

### 3.1 The engine counts, the test does not declare

| Count | Who counts it |
|---|---|
| `cases` | `pbt`: predicate calls made by the case loop that returned. Shrink calls are not counted. Nothing is emitted unless the verdict is a pass |
| `iterations` | `fuzz`: `mutation.calls`, from a campaign whose report is `clean` |
| `accepted` | `fuzz`: mutation calls whose `run` returned |
| `codes` | `fuzz`: the string `code` of each value `run` threw |
| `distinct` | `fuzz`: distinct mutants by content hash (reported; no floor yet, D-6) |

For `accepted` and `codes` the engine must see the outcome itself. Today the
target returns only `pass` or `crash`, and the tallies are lz77's. So `fuzz`
gains a second target shape (D-5):

```ts
{ run: (input) => result,             // the engine calls it and catches
  check: (input, outcome) => boolean, // the test's oracle
  refusal: (thrown) => string | null }// a code, or null: a crash
```

The classification is still made by head functions. What the engine adds is
that each count is a call it made.

**Only exactly `true` passes.** While a sink is connected, a property's
predicate and a target's `check` must return the boolean `true`. Anything else
is a failure: `undefined`, a truthy value, and above all a **thenable**, which
would otherwise count as truthy before it had settled, or after it rejects. A
thenable from `run` or `refusal` is a failure too, so a rejected `run` is never
"accepted". The engine judges the raw returned value, before any wrapper turns
it into a boolean (today `assertProperty` passes everything but `false`). With
no sink connected, other users of the engines see no change.

The test's name is **not** an argument from the test. It is the full name of
the test the runner is executing.

**DECIDED (coordinator, 2026-12-28, from E0 Linux results).** A campaign is attributed by the **async
context it runs in**, not by one "current name". E0 showed that a current name
credits work left by one test (a timer, or the body of a timed-out test) to the
next test, which could then pass its floor with no campaign of its own. So
`test-bootstrap` wraps every test body: the wrapper takes the full name from
node's test context and runs the body inside an `AsyncLocalStorage` store of
its own. A campaign counts only when the store it starts in is that of **the
test now running**. Anything else, deferred work outside its own test's run
included, is `outside-test` and is never credited. A campaign in a hook or at
module scope is `outside-test` too. The wrapper keeps the body's parameter
count (node picks the `done` style by it) and, for a `done` body, wraps `done`.

**The name is read with a captured getter.** The preload takes the original
`fullName` getter of node's `TestContext.prototype` (and the `name` getter, if
it is used) before any module of the change loads, and the wrapper calls that
captured getter, never the property. Node exports no `TestContext`, so the
preload gets the prototype from the context of a root `before` hook that it
registers itself: under 22.23.5 that hook runs as it is registered, during the
preload's own evaluation (tried on Linux). If it has not run when registration
returns, the preload refuses to connect.

**The seam observes only the real `node:test` runner,** the one that
`test-bootstrap` binds to `node:test`. `createRunner(host)` with a fake host is
not observed: the fake's test names are never used, and a campaign run under it
outside a real test is `outside-test`. A fake host that runs a body inside a
real test's body is still in that test's async context, so its campaign counts
as that real test's, under the one-campaign rule.

**DECIDED (coordinator, 2026-12-28, from E0 Linux results).** **Tests in an evidence action may not
overlap** in one process. While the seam is taken, the wrapper **refuses** a
`concurrency` option on `describe`, `it` or `test` with any value other than
`1` or `false`: it records `concurrency-option` and throws.
`--test-concurrency=1` is not enough, since it does not override that option.
Detecting a test that starts while another is running (`concurrent-test`) stays
as a second layer. This replaces the earlier rule that forbade concurrency
until E0 had shown `AsyncLocalStorage` reliable; concurrency stays forbidden.

**DECIDED (coordinator, 2026-12-28, from E0 Linux results).** Each engine calls the sink's
`begin(engine)` before the first case or mutation of a campaign. A second
`begin` of one engine inside one test is `second-campaign`, **whether or not the
first campaign passed**, so a failed campaign swallowed by `try/catch` cannot
be followed by a trivial one that is credited.

**A violation is written to the record, not only thrown.** A test can catch a
throw. The sink appends a violation line at once, before the engine throws:

| Violation | When |
|---|---|
| `second-campaign` | a second `begin` of one engine in one test, after a passed or a failed campaign |
| `outside-test` | a campaign whose async context is not that of the test now running (none, a hook, or work left by another test) |
| `second-connect` | `connectEvidence` called again |
| `concurrent-test` | a test starts while another is running |
| `concurrency-option` | a test or suite asks for `concurrency` other than `1` or `false` |
| `not-true` | a predicate, `check`, `run` or `refusal` broke the rule above |

Any violation line fails the action, whatever the tests reported.

### 3.2 How the record leaves the process

The engines stay free of dependencies and of host access (P24, P27, CLAUDE.md
rules 16-17). Each gains one injected seam, of the kind `never-pass` already
uses:

```ts
connectEvidence(sink: {
  begin(engine: "pbt" | "fuzz"): void   // before the first case or mutation
  record(e: PropertyEvidence | FuzzEvidence): void
  violation(kind: ViolationKind): void
}): void
// may be called once; a second call records a violation and throws
```

`begin` writes any `outside-test` or `second-campaign` line and then throws.

A new internal package, `typescript/kiln-evidence`, composes them (D-4). It may
not add any npm dependency: it depends only on `pbt`, `fuzz` and
`test-bootstrap` by `file:` link, with nothing from the registry at run time.
Building it needs the compiler, so it carries only the build-time
`devDependencies` that the other `dep:` packages carry, at the same locked
versions. Its preload entry is added to the test argv **by the base-built
plugin**, only for `property` and `fuzz`, as the **absolute `file:` URL of the
staged, base-built file**:

```text
node --import file:///<work>/code/packages/typescript/kiln-evidence/dist/preload.js … --test …
```

**What is recorded is a placeholder, not the URL.** The absolute URL differs
between machines and work trees, so the plugin's argv, and therefore the action
definition in a run record and its digest, holds
`<kiln-evidence-preload>` (and `<never-pass-preload>` for `never-pass`). The
core expands the placeholder only when it starts the process, as it does
`{tmp}`. What the placeholder stands for is held by the engine digest.

A bare specifier is not used: `--import @coding-adventures/kiln-evidence/preload`
is resolved from the package under test, and a package that takes that name can
answer it with its own file by self-reference. The plugin also **refuses any
head package that states the name of a judge or engine package**
(`@coding-adventures/test-bootstrap`, `pbt`, `fuzz`, `kiln-evidence`) outside
that package's own directory, nested `package.json` files included. The plugin
already refuses `exports` in the judged package, so this is a second layer. The
`never-pass` preload of KILN22 §4.2 is passed by absolute URL in the same way.

**DECIDED (coordinator, 2026-12-28, from E0 Linux results).** Under node 22.23.5 an `--import`
preload runs **only in the test files' child processes**, not in the
`node --test` runner. The children inherit the directory variable from the
runner, so no rule about keeping it for them is needed. The preload keeps a
guard: if `NODE_TEST_CONTEXT` is absent, that is, outside a `node --test`
child, it **refuses to connect**: no sink, no file. The missing records then
fail the action. Inside a child it may delete the directory variable after
capturing it.

Before any module of the change loads, the preload reads the evidence
directory's path, **creates and opens its own file**, captures the built-ins it
writes with, connects both sinks and takes the once-only current-test seam of
`test-bootstrap`'s runner (the body wrapper of §3.1, which holds the
`AsyncLocalStorage`). It writes through one host file. Test code never receives
the sink. The package joins the judge: built from base, a gate path, a judge
source, and part of the engine digest (§5.2 of KILN22), as do the D-7 scan and
its allowlist (§4.1).

**Supply chain.** `kiln-evidence` is held to these, each by a check in the
base-built validator that fails closed:

| Rule | Check |
|---|---|
| never published | `"private": true` |
| nothing new from the registry | every lockfile entry that is not one of the in-repo `file:` links is in the closure of the build-time `devDependencies`, **transitive entries included** (for example `undici-types`, under `@types/node`), with `resolved` and `integrity` **identical** to the same entry in `test-bootstrap`'s lockfile. An entry outside that closure, one `test-bootstrap`'s lockfile lacks, or a missing field fails |
| no install-time code | no `preinstall`, `install`, `postinstall` or `prepare` script (and fetches keep `--ignore-scripts`) |
| least authority | it has a `required_capabilities.json` that grants writes to the evidence directory only, and the one read of the variable that names that directory |

The preload and the tests must load the **same instance** of each engine, as
`never-pass` requires. A second or vendored copy has no sink, so it records
nothing, and the judge fails for a missing record.

**DECIDED (coordinator, 2026-12-28, from E0 Linux results).** `--preserve-symlinks` and
`NODE_PRESERVE_SYMLINKS` split every engine reached through a `file:` link into
two instances. Kiln **refuses or unsets** both for an evidence action (the
plugin's argv never carries the flag, and the variable is not passed, neither
directly nor inside `NODE_OPTIONS`). A split instance, however it arises,
**fails closed**: no records, so `evidence-missing`.

Without the preload (lz77's `BUILD`, until 5b removes it) no sink is connected,
the engines behave as before, and nothing is written.

**The spike E0 comes first and gates every other step.** Its Linux results are
in [KILN23-e0-results.md](KILN23-e0-results.md).

| E0 must show, on all three systems | Linux | If it fails on Windows or macOS |
|---|---|---|
| in a staged tree, the `file:` links give the preload and the tests one instance of each engine | shown (a copied layout, not yet a run through `kiln pilot`) | the preload design is withdrawn. Proposed instead: `kiln-evidence` re-exports the engines and tests import them from it, so there is one resolution path. That is spiked and §3.2 amended before E1 |
| with `node --test` and `--import`, the test files' child processes load the preload, have the directory variable and write the records | shown | the preload passes the directory another proven way (for example in the preload URL's query). §3.2 is amended before E1 |
| under node 22.23.5 the body wrapper gives the full name, and `AsyncLocalStorage` keeps each campaign with its own test | shown | no fallback is known. §3.1 is redesigned before E1 |
| the reader of §3.3 works, and on Windows the owner rule holds | **partly shown** (the `os.Root` form). Still to prove in Go: the other-owner check, the size bound, and `nlink` refusal of a hard link | §3.3 is amended before E3; a check is never dropped or made advisory |

**DECIDED (coordinator, 2026-12-28, from E0 Linux results).** **E0 stays OPEN** until the Windows and
macOS lists of §6 of the results file are proven. **E1 and every later step may
not merge before then.** The cross-system proof runs as a spike started by
`workflow_dispatch` on a branch, scheduled once CI allows. If it fails and no
fallback holds, no later step starts: the floors stay advisory, §5's
precondition is not met, and slice 6 does not skip `property` or `fuzz`. Its
result, either way, is written into this section before E1.

On a `windows-2025` runner E0 must show which owner SID a file the preload
creates actually has, and that the rule of §3.3 accepts it and refuses another
user's.

### 3.3 Format

One file per test process, in a directory in the action's scratch space that
the plugin names, as `RangeDir` is named for coverage (D-2):
`{tmp}/kiln-evidence/<pid>.jsonl`. One canonical JSON object per line:

```json
{"schema":"kiln-evidence/2","engine":"pbt","test":"s > p","cases":1000}
{"schema":"kiln-evidence/2","engine":"fuzz","test":"s > fuzz target x","iterations":20000,"accepted":4100,"distinct":18000,"codes":["INVALID_TOKEN"]}
{"schema":"kiln-evidence/2","violation":"second-campaign"}
```

`codes` is sorted and unique. There are no timestamps, inputs, seeds or thrown
messages (CWE-209). Numbers are integers from 0 to 1,000,000,000,000. There is
**no MAC** (D-3): any key the process can use, code in the process can
recover.

`kp.TestRunResult` gains `Evidence map[string][]byte`, read by the core after
the process group is killed, as `Ranges` is.

**The directory is Kiln's.** For each action Kiln creates a fresh evidence
directory with an exclusive create (an existing one fails the action) and mode
0700. The preload creates its file with an exclusive create too.

**The reader refuses** (D-2), before the judge sees any bytes, anything that is
not a plain, owned, bounded file in that directory:

| Step | Linux and macOS | Windows |
|---|---|---|
| the **directory** | open with `O_DIRECTORY\|O_NOFOLLOW` (a link in its place fails); `fstat` **the handle**: a directory, owned as below. Then `os.OpenRoot`, and require `os.SameFile` of the root's `.` and the held handle | open with `OPEN_REPARSE_POINT`, not shared for delete, so it cannot be swapped while held; **on the handle**: a directory, **not a reparse point** of any kind, and the owner read from the handle, as below |
| listing | list the held handle | list the open handle |
| each file | `root.Lstat(name)`, then `root.OpenFile(name, O_RDONLY\|O_NONBLOCK)` (so a FIFO cannot block) | open with `OPEN_REPARSE_POINT` under the held directory |
| then, on the handle | `fstat`: a regular file, the owner, the size, **`nlink == 1`**; the `lstat` result must be a regular file and **the same file** (`os.SameFile`) as the `fstat` result | **every** reparse point is rejected; a regular file, the size, **a link count of 1**, and the owner read **from the handle** |

**DECIDED (coordinator, 2026-12-28, from E0 Linux results).** The Linux and macOS column is the `os.Root`
form with same-file checks, because Go's standard library has no `openat` on
macOS. **The checks are all required:** `os.Root` follows a link inside the
root even with `O_NOFOLLOW`, and `os.OpenRoot` follows a directory link. A hard
link passes every other check, so a file must have exactly one link. The form
was tried on Linux only.

The directory's checks come first: if one fails, nothing in it is listed or
opened. The file checks do not stand in for them, nor they for the file checks.
A check made by name (`lstat`) is never trusted alone: the file opened must be
the same file, and the other checks are made on its handle. Size bounds (§3.4) are applied while reading, not from the stated size
alone. Duplicate records are detected **across all files**, not within one.

**Owners.** On Linux and macOS: the user id running Kiln. On Windows: the SID
of the run's user, or `BUILTIN\Administrators` **only when** Kiln's process
token is elevated and that group is the token's default owner (as objects made
by an elevated process are then owned by it). E0 proves this. A host that
cannot establish an owner fails. The owner check does not stop head code, which
runs as that same user.

**DECIDED (coordinator, 2026-12-28, from E0 Linux results).** Reading an owner from a handle on Windows
needs `GetSecurityInfo`, which Go's standard library does not export.
`golang.org/x/sys/windows` provides it, but it is **not** in Kiln's `go.mod`
(checked 2026-12-28: no `golang.org/x` requirement in Kiln, its plugins or the
Go modules it uses; D24 allows no third-party module, and
`TestNoThirdPartyDependencies` enforces that). Adding it is a new dependency
that **needs owner review**: it is an open item (§7.1) and blocks the Windows
reader of E3. `GetSecurityInfo` is never hand-rolled through
`syscall.NewLazyDLL` without review.

### 3.4 Judging, fail closed

The floors, the marker raises and the Warrant code set are applied exactly as
in slice 4b, now to these records. Each row is a failure:

| Condition | Code |
|---|---|
| the directory is absent or unreadable, or holds anything but regular `<digits>.jsonl` files | `evidence-record` |
| the directory or a file is a symbolic link, or is not owned as §3.3 requires | `evidence-record` |
| a file with more than one hard link | `evidence-record` |
| a file over 1 MiB, more than 64 files, more than 4,096 records, or a code set over 512 | `evidence-record` |
| a line that is not exactly the schema: unknown or repeated key, wrong type, no final newline, a code outside `[A-Z0-9_]{1,64}` | `evidence-record` |
| a record for a test that is not declared, did not pass, or may not record; an engine that does not match the action | `evidence-record` |
| two records for one test, in one file or across files | `evidence-record` |
| any violation line (§3.1) | `evidence-record` |
| `accepted` or `distinct` above `iterations` | `evidence-record` |
| a declared test with no record | `evidence-missing` |
| below a floor | `evidence-below-floor` |
| a contract code missing, or one the contract does not state | `evidence-code-missing`, `evidence-code-unknown` |
| after the cutover, a printed `# kiln-evidence` line (D-9) | `evidence-record` |

"No records" is never "nothing to check". The requirement comes from the base
judge and the action's name, not from anything head declares. Failure text
carries no more than slice 4b's does.

## 4. What head can still do, and what the floor then means

Head owns the test bodies, the generators, the corpus, the oracle and `src/`.

| Head does | In-process emission (D-1 a) | Separate process (D-1 b, c) |
|---|---|---|
| lowers `CASES`, or prints a number | **caught** | caught |
| uses its own or a copied engine | **caught** | caught |
| writes the record file with `node:fs` | the D-7 scan refuses the forms of §4.1; its residuals pass | caught only with OS isolation |
| reads the sink through `node:inspector`, or subverts the runtime | passes | caught only with OS isolation |
| a predicate that returns `true`, a constant generator, a target that never calls lz77 | passes | passes |
| a `run` that throws whichever codes are wanted | passes | passes |
| runs a trivial campaign in the test and the real one elsewhere | passes | passes |
| alters the judge or its report from the runner (§5.4) | passes | caught only with OS isolation |

So, with in-process emission, a floor guarantees:

> Unless any code of the change loaded into the process (tests, their helpers
> or `src/`) deliberately writes the record file or subverts the process, then
> in each declared test the base-built engine made at least N calls of a
> function **head chose**, each returned `true`, and (for fuzz) `run` returned
> at least A times and each contract code was thrown.

It does **not** guarantee that the calls exercised lz77 or asserted anything.
What limits that stays as it is: per-action 95% coverage of `src/`, the range
judge, and review of the diff. `never-pass` runs `unit` only.

**This is friction under CLAUDE.md rule 19 (defence in depth). It is NOT a
trust boundary against a hostile author**, and neither KILN22 nor any report may
say it is. What changes is the kind of edit needed: a false number today is one
`console.log` that looks like ordinary test code; afterwards it is deliberate
host access in code of the change, which the D-7 scan refuses in the forms
listed below.

Two negative controls pin these limits (§6), so the claim cannot drift.

### 4.1 The D-7 scan

A base-built scan over the **syntax tree** of **every module of the change that
is loaded into the test process**: test files, their helpers and `src/`, not
test files alone. It parses with the locked TypeScript compiler's parser, so
names are compared after parsing (a `\u0065val` identifier is `eval`). A file
that does not parse cleanly **fails**. A module in any other form (`.js`,
`.cjs`, `.mjs`, `.jsx`, `.node`, `.wasm`) fails.

**Imports are an allow-list, not a deny-list.** It applies to `import`,
`export … from`, `import()` and `require`. Type-only imports are erased and
ignored.

| Permitted specifier |
|---|
| a relative path that resolves to another scanned source of the package |
| exactly `@coding-adventures/test-bootstrap`, `@coding-adventures/pbt` or `@coding-adventures/fuzz` (no subpath) |

Everything else fails: `node:` names, the bare built-ins (`fs`,
`child_process`, `module`, `inspector`, `vm`, `worker_threads` and the rest),
every third-party package, `data:`, `file:` and absolute URLs, and an
`import()` whose argument is not a string literal.

**Constructs refused:** `process`, `require`, `createRequire`, `module`,
`eval`, `Function`, `globalThis`, `global`, and reading a property named
`constructor` (dotted, by a literal key, or **destructured**, as in
`const { constructor: F } = async () => {}`, in a declaration, a parameter or
an assignment, renamed or not), which otherwise reaches `Function` through
`(()=>{}).constructor("…")`. A class's own `constructor` declaration is not a
read and is allowed.

An **allowlist entry** (file, construct or specifier, reason) is a base-built
exception. It opens that construct **for the whole file**, not for one line or
one use, and should be read that way when it is added.

**Known residuals. These pass:**

- a computed property key that is not a literal (`x["construc" + "tor"]`,
  `Reflect.get(x, key)`); refusing all computed access would refuse ordinary
  indexing;
- `Reflect.get(x, "constructor")`, even with the literal: the name is an
  argument of a call, not a property read in the syntax tree;
- anything an allowed package exports that reaches the host
  (`test-bootstrap` exports more than its test API), and a defect in one;
- patching a built-in that base code reads after the change has loaded;
- redefining `fullName` or `name` on `TestContext.prototype`, reached with
  `Object.getPrototypeOf(t)`. The captured getter of §3.1 is not affected by
  it; subverting the getter or the process by another route is the row
  "subverts the runtime" of §4;
- anything inside a file whose allowlist entry opens the construct;
- a form nobody has thought of. The list is what is known, not what is possible.

## 5. History check and slice 6

**5b history check.** It counts clean gate reports of `main` over 20 runs and 7
days and does not ask whether the judge changed. So this work does not reset
the count, **unless** a step turns `main` red or unclean, which would restart
it. The order of §7 keeps every step green: the judge accepts the new records
before the package writes them, and requires them only after the package on
base does. A pull request that changes `evidence` rules changes gate paths, so
`retired` and these steps are never in one pull request.

**Slice 6.**

- Precondition added: steps E2-E8 of §7 are on `main`. That includes the
  scan **enforcing** and printed lines refused (E7, after E6), and `fuzz`
  declaring the Warrant contract (E8, owed by slice 4b, D3's two-pull-request
  plan).
- **Requirement.** Every `pilot/run-*.json` of `property` and `fuzz` states the
  **effective floors** (for each of cases, iterations and accepted, the higher
  of the plugin's and the marker's) in the action definition, so they are part
  of the digest, and a raised floor matches no earlier record. A record without
  them, or whose floors are not the ones the judge computes, is refused. Today
  a marker raise need not change the digest, and the action could be skipped on
  a record made under the lower floor.
- A run record means "the base gate ran this state traced and passed", floors
  included.
- **Every action**, not only `property` and `fuzz`, is skipped only when its
  inputs digest matches a record produced on `main`: one already merged there,
  never the judged pull request's own (D-8, §9.1).
- The new engine package and the engine changes are in the engine digest, so
  they invalidate earlier records. `rule_version` is raised.
- A skipped action produces no evidence and needs none: its record is the
  evidence. The traced run of §7.2 rule 2 must allow the evidence directory
  under `{tmp}`.
- Records inherit §4's limit: a forged run that passes becomes a record. The
  daily full build reruns everything but cannot detect a forgery either.

## 6. Negative controls

| Plant | Required result |
|---|---|
| a test prints a large `cases` line and runs 10 cases | `evidence-below-floor` |
| the test runs no campaign, or a vendored copy of the engine | `evidence-missing` |
| the preload removed from the argv (fake pack) | `evidence-missing` |
| test code calls `connectEvidence`, inside `try/catch` | `evidence-record` (a `second-connect` line) |
| a failing property, or a campaign with a crash | no record; fails |
| a second campaign in one test, or a campaign outside a test, each inside `try/catch` | `evidence-record` |
| a **failed** campaign inside `try/catch`, then a passing one in the same test | `evidence-record` (`second-campaign`) |
| a campaign from a timer or a timed-out body of another test, inside `try/catch` | `evidence-record` (`outside-test`); the other test is not credited |
| `concurrency: true`, or `2`, on a `describe` or a test | `evidence-record` (`concurrency-option`) |
| two tests of a file running concurrently despite the refusal (fake seam) | `evidence-record` (`concurrent-test`) |
| a campaign under `createRunner` with a fake host, outside a real test, inside `try/catch` | `evidence-record` (`outside-test`); no record carries the fake's test name |
| `fullName` redefined on `TestContext.prototype` by head code (fake seam) | records still carry the real names |
| the preload loaded outside a `node --test` child | it connects nothing and creates no file |
| `--preserve-symlinks` or `NODE_PRESERVE_SYMLINKS` asked for | refused or unset; a forced split gives `evidence-missing` |
| a hard link to another file in place of an evidence file | `evidence-record` |
| a predicate or `check` returning a resolved, rejected or pending Promise, `1` or nothing; a `run` returning a Promise | the action fails; no record |
| the judged package takes the name `@coding-adventures/kiln-evidence` and exports its own `preload` | refused; and the argv still names the base-built file |
| one test recorded in two files | `evidence-record` |
| evidence file truncated, extra key, repeated key, symlink, directory, oversized, too many | `evidence-record` |
| a record for an undeclared, failed or `unit` test; two for one test | `evidence-record` |
| `iterations` 19,999; a contract code never thrown; a code not in the contract | the matching failure |
| marker raises a floor | the record's digest changes |
| a link, reparse point, FIFO or another user's file in place of an evidence file or directory | `evidence-record` |
| the evidence directory already exists before the action | the action fails |
| each of `import "fs"`, `import("node:vm")`, `export * from "child_process"`, a `data:` import, `require`, `createRequire`, `globalThis.process`, `(()=>{}).constructor("…")`, `\u0065val`, in a test, a helper and `src/` | the D-7 scan fails |
| a `.js` or `.mjs` module, or a file that does not parse | the scan fails |
| `kiln-evidence` without `private`, with an install script, or with a lockfile entry that differs | the validator fails |
| `const { constructor: F } = async () => {}` | the D-7 scan fails |
| **known gap:** a non-literal computed key, or `Reflect.get(x, "constructor")`, that reaches `Function` | **passes** the scan |
| a test imports `node:fs`, and no allowlist entry covers it | the D-7 scan fails (from E7) |
| an allowlist entry without a reason | the scan fails |
| a run record without the effective floors, or with lower ones | refused; nothing skipped |
| a matching record that only the judged pull request adds, for any action | nothing skipped |
| **known gap:** a predicate that only returns `true` | **passes** |
| **known gap:** a test reaches the file system in a form the scan does not see and writes a well-formed record | **passes** (until D-1 c) |

## 7. Migration

E0 is first and gates everything else: it is **open** (§3.2), and E1 and later
steps may not merge until it is closed. Each later step is one pull request
(E8 is two) and leaves `main` green. A gate-path step carries no records and no
lz77 change.

| Step | Gate path | Change |
|---|---|---|
| E0 | - | spike of §3.2, the Windows owner rule included; nothing merged but its results. Linux done; Windows and macOS **open**, by `workflow_dispatch` on a branch once CI allows |
| E1 | yes | the D-7 scan, **reporting only**, run over lz77's tests, helpers and `src/` and the engines' own tests (`pbt`, `fuzz`, `test-bootstrap`). Each exception becomes an explicit allowlist entry (file, construct, reason) held by the base-built scan. No pattern or directory entries |
| E2 | yes | `pbt` and `fuzz`: `connectEvidence`, `begin`, counting, the `run`/`check` target; `test-bootstrap`: the current-test seam, as a body wrapper with `AsyncLocalStorage` that refuses `concurrency` |
| E3 | yes | `typescript/kiln-evidence`; the guarded reader of §3.3, with its Windows owner SID check that fails closed; the plugin adds the preload, by absolute URL, when the package takes it, refuses the judge packages' names, and judges any record present; the supply-chain checks of §3.2; `kiln-evidence` added to **both** sparse checkouts of `kiln-pilot.yml`, and to the judge sources, gate paths and engine digest. `distinct` is reported (D-6). Printed records are still required. Also rewords the `movedEvidence` comment (§8) |
| E4 | no | lz77 takes `kiln-evidence` (a `dep:` action) and the new target shape, and keeps its prints |
| E5 | yes | the judge requires engine records and applies the floors to them only. Removing the dependency or action then fails by `evidence-missing` |
| E6 | no | lz77 drops its prints |
| E7 | yes | a printed line fails (D-9); the D-7 scan **enforces** |
| E8 | two | the `fuzz` contract input (owed to slice 6) |

A second package later adopts E4's shape directly.

**A cross-system run before E2, E3, E4 and E5 merge.** A pull request runs the
pilot on Linux and Windows only, and `main` runs macOS once a day, so a step
could turn `main` red on a system its pull request never ran. That would
restart the 5b count (§5). Each of these four steps therefore needs a green
pilot run on **Linux, macOS and Windows** from its branch before it merges: a
`workflow_dispatch` of `ci.yml` with `full_build` and `cross_os_full`. The
branch must then be one commit on top of `main`, because the job takes `HEAD^1`
as the judge's base. The run is linked in the pull request. CI does not enforce
this; it is a rule for whoever lands the step. A dispatch run is never counted
by the history check.

### 7.1 Open follow-ups

The first is filed as issue #24021; the others are recorded only here.

| Follow-up | From | State |
|---|---|---|
| Process split **with** OS isolation: the engine in a parent that head cannot write to, under a separate user or sandbox. Isolation goes straight to this; the split without isolation is not to be built | D-1 | open, #24021 |
| Measure the V8 call-count cross-check (how often it would fire, what it costs, what it misses) | D-3 | open |
| Set a floor for distinct fuzz inputs from the reported values | D-6 | open |
| Owner review of `golang.org/x/sys/windows` in Kiln (or another reviewed way to read an owner from a handle); blocks the Windows reader of E3 | §3.3, E0 | open |
| Prove the Windows and macOS lists of the E0 results; gates E1 and later | E0 | open |

## 8. Item 1: the per-name ratchet (lands earlier, already built)

It is **not** part of this work. It is on `claude/kiln22-per-name-ratchet-1798436468`
(`7c1fc38a55d`, queued in #23732) and KILN22 slice 4b already states it. For
this amendment's record, `validate` reports `evidence-removed` when, at head:

- a base `property` test name is in any other action's tests; or
- a base fuzz target (compared with the `fuzz target ` prefix removed from the
  test's own name, suites included, case exact) is in another action under
  either spelling, or in `fuzz` without the prefix.

Counts must still not fall. It reads declarations, so engine records do not
change it. Left over, from its review: the `movedEvidence` comment should say
that a change of case is a rename, which the check does not see (E3); a base
`fuzz` action holding both `s > fuzz target x` and `s > x` is refused on every
change (fails closed; left); and a move **and** rename is still unseen. Engine
records do not close that last one.

## 9. Decisions

All **DECIDED (by the coordinator, 2026-12-28)**.

| # | Question | Decided | Not taken | Terms of the decision |
|---|---|---|---|---|
| D-1 | How far to trust the record | **a**: in-process engine emission (§3), before slice 6 | b: engine in a parent process, same user. c: b plus OS isolation | Friction under CLAUDE.md rule 19, not a trust boundary against a hostile author (§4). When isolation is needed it goes straight to **c**, never b. c is an open follow-up (§7.1, #24021) |
| D-2 | The channel | **a**: a file under the action's `{tmp}` | b: TAP diagnostics with a nonce. c: a descriptor held by Kiln | The reader refuses a symlink, a non-regular file and a file not owned by the run's user, and enforces size bounds (§3.3) |
| D-3 | Integrity | **a**: strict schema and size bounds | b: HMAC with a per-run key | c (V8 call-count cross-check) is a measured follow-up (§7.1) |
| D-4 | Where the composition lives | **a**: new internal package `kiln-evidence` | b: `test-bootstrap` depends on the engines (breaks P24). c: engines read the environment (ambient authority) | It may not add any npm dependency (§3.2) |
| D-5 | `accepted` and `codes` | **a**: the engine classifies, through `run`/`check`/`refusal` | b: the target returns a label. c: keep printing them | |
| D-6 | Distinct fuzz inputs | **b**: report now, set a floor later | a: nothing. c: a floor now | |
| D-7 | Host access in test files | **b**: a base-built scan of host access | a: nothing. c: Node's `--permission` | Friction only. Specified in §4.1 (tightened by the spec review: an import allow-list over every loaded module). First measure lz77's and the engines' own tests against it; each exception is an explicit allowlist entry with a reason (E1) |
| D-8 | Slice 6 | **a**: `property` and `fuzz` may be skipped once E2-E8 are on `main` | b: never skip those two until D-1 c. c: slice 6 waits for D-1 c | For **every** action, a skip applies only when the inputs digest, which includes the effective floors (§5), matches a record produced on `main`, meaning one already merged there; never the judged pull request's own (§9.1) |
| D-9 | A printed `kiln-evidence` line after the cutover | **a**: it fails | b: ignore it | |

### 9.1 What "a record produced on `main`" means

**DECIDED (by the coordinator, 2026-12-28).** It means a record **already merged
to `main`**, never the judged pull request's own. That is KILN22's existing
model: records are added by pull requests (§7.2), the skip decision reads the
log as it is on base (§6, §7.2 rule 4), and P4 keeps the committed log as the
only record across runs. No new record source, and nothing in P4 or §7.2
changes.

The condition applies to **every** action, not only `property` and `fuzz`. Such
a record was first proven by the run of the pull request that added it; what
never happens is that run's record enabling a skip before it is merged.

### 9.2 Amendments from the Linux half of E0

All **DECIDED (coordinator, 2026-12-28, from E0 Linux results)**.

| # | Decided | Where |
|---|---|---|
| D-10 | The preload runs only in test-file children; it refuses to connect without `NODE_TEST_CONTEXT`. `--preserve-symlinks` and `NODE_PRESERVE_SYMLINKS` are refused or unset, and a split instance fails closed | §3.2 |
| D-11 | Attribution by a `test-bootstrap` body wrapper with `AsyncLocalStorage`, not one current name; the wrapper refuses `concurrency`; overlap detection stays; work outside its test's context is a violation | §3.1 |
| D-12 | The sink has `begin(engine)`; any second `begin` of an engine in a test is `second-campaign` | §3.1, §3.2 |
| D-13 | The reader uses `os.Root` with same-file checks on Linux and macOS, and requires one hard link. `golang.org/x/sys/windows` is not yet a Kiln dependency and needs owner review | §3.3 |
| D-14 | E0 stays open until Windows and macOS are proven; E1 and later may not merge before | §3.2, §7 |
