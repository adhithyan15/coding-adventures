# KILN23 E0 — spike results

Results of the E0 spike of [KILN23](KILN23-engine-evidence-records.md) (§7).
Issue #23740. **Linux amd64 only**, Node v22.23.5, Go 1.24.7, run as root.
Windows and macOS were not run (§6 below). E0 is therefore **not complete**.

## Summary

| # | Question | Result on Linux | Spec |
|---|---|---|---|
| 1 | Which processes run the `--import` preload | only the test files' processes, **not the runner** | §3.2 wrong: amend |
| 2 | One engine instance through the `file:` links | **yes**, by object identity | holds |
| 3 | Current test name from the runner | **yes**, `t.fullName`. A name alone misattributes late work | §3.1, §3.2 amend |
| 3b | No concurrency | default inside a file is sequential; `--test-concurrency=1` cannot force it | §3.1 amend |
| 4 | Violation line survives `try/catch` | **yes**, also `SIGKILL` and `process.exit` | holds; sink interface too narrow |
| 5 | §3.3 open-handle rules | work with `openat` (Go, Linux). Node has no `openat`; Go has none on macOS | §3.3 amend |

## Method

Scratch copies of `pbt`, `fuzz`, `test-bootstrap` and `lz77` (tracked files,
same relative layout), `npm ci --ignore-scripts` in each. The seams were added
to the **copies' source** and compiled with `tsc`; nothing was patched at run
time. A spike `typescript/kiln-evidence` had three `file:` dependencies and a
hand-written `dist/preload.js`. Test runs used the plugin's shape of argv:

```text
node --import file:///<stage>/code/packages/typescript/kiln-evidence/dist/preload.js --test <files>
```

The spike seams, in short:

```ts
// pbt, fuzz: connectEvidence(sink) once; a second call writes
// "second-connect", then throws. A record is emitted on a passing campaign.
// pbt: with a sink, only `true` passes, else "not-true" is written.

// test-bootstrap/runner: connectCurrentTest(observer), once. Each test body
// is wrapped, keeping its arity:
(t) => observer(t, () => body.call(this, t))

// preload: origin = new AsyncLocalStorage(); current = undefined
observer(t, run): if current -> "concurrent-test";
                  current = {name: t.fullName}; origin.run(current, run); clear
sink.record():    test = origin.getStore();
                  if !test || test !== current -> "outside-test"
                  if this engine already seen in test -> "second-campaign"
// file: openSync(`${dir}/${process.pid}.jsonl`, "wx", 0o600); writeSync
```

This is not the E2 or E3 code: `fuzz` counted `iterations` only, and the
`run`/`check`/`refusal` target (D-5) was not built.

"Staged tree" means: the layout above, and also a `cp -a` of it to another
directory (files copied, relative links kept, which is what `stageInputs` and
`stageUses` do). The spike did **not** run through `kiln pilot` itself; the
plugin change does not exist yet.

### A run on lz77's real tests

`property.test.js` with the plugin's coverage flags: 59 of 59 pass, coverage
thresholds hold, one file, **59 `pbt` records of 1000 cases, no violation**,
and the record names equal the printed names. `fuzz.test.js`: 3 `fuzz` records
of 20000 iterations, named as the tests are, no violation. So lz77 as written
does not trip `second-campaign` or `outside-test`.

## 1. Which processes load the preload

A preload that logged `pid`, `ppid`, `NODE_TEST_CONTEXT`, `execArgv` and one
variable, with two test files and one `node -e` grandchild.

| Invocation | Preload runs in |
|---|---|
| `node --import P --test a b` (also one file, also the coverage flags) | each test file's process only; `NODE_TEST_CONTEXT=child-v8` |
| `NODE_OPTIONS=--import=P node --test a` | the test file's process **and grandchildren**; not the runner |
| `node --require R --test a b` (control) | the runner **and** the children |
| `node --import P a` (no `--test`) | that process; `NODE_TEST_CONTEXT` unset |
| `--experimental-test-isolation=none` | the one process; `NODE_TEST_CONTEXT` unset |

- **Contradicts §3.2** ("probably in the runner"). The child processes get the
  variable from the runner's environment, and the runner never runs the
  preload, so it cannot delete it. Deleting it unconditionally in the preload
  worked. Keeping the guard `NODE_TEST_CONTEXT !== undefined` also works, and
  is safer if a later Node changes this: keep the guard, drop the reasoning.
- Deleting works: the test file and the grandchildren it spawns then see no
  variable. Not deleting: both inherit it. A grandchild does not inherit
  `--import` given on the command line.
- Node 24.22.3 gave the same: two files, two `child-v8` preloads.
- A preload with the variable unset tried to open `undefined/<pid>.jsonl`.
  The real preload must refuse an unset or non-absolute directory.
- Side finding: with `NODE_TEST_CONTEXT` already set in the runner's
  environment, `node --test` **runs no file and exits 0**. Kiln builds an
  action's environment from a list, so this is not reachable there as far as
  was read; the judge's missing-test check also covers it.
- The comment in `test-bootstrap/src/never-pass.ts` ("in the runner and in the
  process of every test file") is wrong for 22.23.5.

## 2. One instance of each engine

The preload put its `import * as` namespaces of `pbt`, `fuzz` and
`test-bootstrap` into a `Map` in a small module imported by absolute URL; a
test file under `lz77` compared them with `===`.

| Case | Same object |
|---|---|
| normal; through a symlinked work directory; relocated copy | yes, all three |
| control: a vendored copy of `pbt/dist` | no |
| control: `--preserve-symlinks`, or `NODE_PRESERVE_SYMLINKS=1` | **no, all three** |

`npm ci` of lz77 under the pinned npm 11.13.0 makes the same relative links.
Kiln's environment list does not pass `NODE_PRESERVE_SYMLINKS` to a test
action; the plugin's argv must never carry `--preserve-symlinks`. Either would
fail closed (`evidence-missing`).

## 3. The current test name

`fullName`, on the context node gives a test body (and a root `beforeEach`), is
`suite > nested > name`, under 22.23.5, for sync, async, `it` in nested
`describe`, failing and todo tests. The test supplies only its title.

**Hooks from the preload are not enough.** Root `beforeEach`/`afterEach` from
`node:test` do give the name, but:

- a callback left by one test (a timer, or the body of a timed-out test) that
  runs a campaign later is **credited to the next test**, which can then pass
  its floor with no campaign of its own;
- a campaign in the test's own `beforeEach` counts for the test;
- `AsyncLocalStorage.enterWith` in a hook did not reach the body.

**A body wrapper plus `AsyncLocalStorage` works.** `als.run` around each body
kept the originating test through `await`, microtasks, timers and the late
body of a timed-out test. The sink accepts a campaign only when the store is
the test now running; the planted deferred campaign wrote `outside-test`, and
a campaign at module scope did too.

So §3.1's "one current name is then enough" is **contradicted**. §3.1 asks E0
to show `AsyncLocalStorage` reliable before it is used: the cases above are
that evidence, on Linux. The seam is the wrapper §3.2 lists as the fallback,
and it should be the design. It must keep the body's arity (node picks the
`done` style by it) and, for a `done` body, wrap `done`.

Not tested: test code can reach `TestContext.prototype` with
`Object.getPrototypeOf(t)`, which the §4.1 scan does not refuse, and so might
redefine `fullName`. Add it to §4's residuals.

### 3b. Concurrency

Tests in one file run one at a time by default, `t.test` calls without `await`
included. `--test-concurrency` limits **files** (processes), and does not
override `describe(name, { concurrency: true }, …)`: with
`--test-concurrency=1` two such tests still overlapped, and were detected
(`concurrent-test`). To *force* no overlap, test-bootstrap's wrapper has to
refuse or drop the `concurrency` option while the seam is taken; otherwise
keep detection, which fails the action.

## 4. Violations and `try/catch`

Each of these was caught by the test, the tests reported pass, and the line was
in the file: `second-connect` (both engines), `second-campaign`, `not-true`
(`1`, a Promise, `false`), `outside-test`, `concurrent-test`. The line also
stayed when the test then killed its own process with `SIGKILL` (runner exit 1)
or called `process.exit(0)` (**runner exit 0**, so only the file catches it).
A missing evidence directory made the preload throw and the run exit 1.

**Gap in §3.2's sink.** With only `record` and `violation`, the sink never
hears of a campaign that failed. `try { failing } catch {}` followed by a
passing campaign in the same test gave **one accepted record and no
`second-campaign`**. That contradicts §3.1 and the §6 row "a failing property
… no record; fails". The sink needs a `begin(engine)` call at the start of each
campaign, and the second-campaign and outside-test rules belong there.

## 5. Open-handle rules (§3.3)

The reader is in Kiln's Go core; Node was tried as asked.

| Check | Node 22 (Linux) | Go 1.24 stdlib (Linux) |
|---|---|---|
| directory link, or a file in the directory's place, with `O_DIRECTORY\|O_NOFOLLOW` | `ENOTDIR` | `ENOTDIR` |
| `fstat` the held directory: type, owner | works | works |
| handle-relative open | **no `openat`**; `/proc/self/fd/<n>/<name>` works and still reached the held directory after it was renamed and replaced | `syscall.Openat` |
| listing the held directory | `readdirSync("/proc/self/fd/<n>")` | `Readdirnames` on the handle |
| file link, `O_NOFOLLOW` | `ELOOP` | `ELOOP` |
| FIFO with `O_NONBLOCK`; a directory | opens without blocking; `fstat` refuses | the same |
| socket | open fails, `ENXIO` | not tried |
| other owner; over 1 MiB | refused by `fstat` | not tried |

`/proc/self/fd` is Linux only; in Node there is no portable equivalent, and
`opendir` followed by a path check would be check-then-open by path.

**What the spec must change:**

1. **macOS has no `openat` in Go's standard library** (`syscall.Openat` does
   not build for darwin), and Kiln takes no third-party module. `os.Root` is
   handle-relative but **follows links inside the root even with
   `O_NOFOLLOW`** (the file link opened). `os.OpenRoot` also **follows a
   directory link**. A sound macOS form, tried on Linux: hold the directory
   with `O_DIRECTORY|O_NOFOLLOW`; `os.OpenRoot`; require `os.SameFile` of the
   two handles' stats; per file `root.Lstat`, then
   `root.OpenFile(name, O_RDONLY|O_NONBLOCK)`, and require `lstat` regular and
   the same file as `fstat`. §3.3 must allow this or name another way.
2. **A hard link passes every listed check** (accepted with `nlink=2`). Add
   `nlink == 1`.

## 6. Still to prove on Windows and macOS

E0 is open until these run. None of them was run here.

**Windows (`windows-2025`)**

- Preload processes: `--import` with a `file:///C:/…` URL runs in the test
  files' processes and they have the variable.
- One instance: npm's `file:` dependencies are junctions there; Kiln recreates
  a link with `root.Symlink`. Check identity in a staged tree, and that drive
  letter case or an 8.3 short path in the preload URL does not load a second
  copy.
- `t.fullName`, the wrapper and `AsyncLocalStorage`, the violation cases.
- **Owner rule:** the owner SID a file made by the preload really has; accepted
  when it is the run's user SID, or `BUILTIN\Administrators` only when Kiln's
  token is elevated **and** that group is the token's default owner
  (`TokenOwner`); another user's file refused. The directory, made by Kiln,
  gets the same check. Go's `syscall` has `TokenOwner` but exports no
  `GetSecurityInfo`: Kiln needs its own `advapi32` call.
- The handle: directory opened with `OPEN_REPARSE_POINT` and without delete
  sharing cannot be swapped or renamed (nor an ancestor) while held; junctions
  and symbolic links rejected as directory and as file; listing from the
  handle; files opened under the held directory (`os.Root` there uses
  `NtCreateFile` relative to the handle, which is not exported elsewhere);
  hard link count.

**macOS**

- Preload processes, one instance (with the `/var` to `/private/var` link), the
  seam, the violation cases.
- §3.3: `O_DIRECTORY|O_NOFOLLOW`, the `os.Root` form above (or another),
  FIFO with `O_NONBLOCK`, owner, `nlink`.

**Linux, in Go**

The reader is only partly shown. Still to prove in Go: refusing another user's
file (tried in Node only), the size bound (Node only), and refusing a hard link
by `nlink` (the hard link was seen to pass, in Node; no refusal was run).

## Follow-ups

The decisions taken on these results are in KILN23 §9.2. Not decided there, and
not done by this spike (no code was edited):

- `code/packages/typescript/test-bootstrap/src/never-pass.ts`: its comment says
  the preload runs "in the runner and in the process of every test file". Under
  22.23.5 it runs only in the test files' processes. Correct the comment.
- The real preload should refuse an unset or non-absolute evidence directory
  (§1).
- Add to KILN23's known residuals, once tried: redefining `fullName` on
  `TestContext.prototype` (§3).

