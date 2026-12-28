# KILN23 — Engine-emitted evidence records (amends KILN22)

**Status:** proposal. The decisions of §9 are **open** until the owner makes
them; the text follows the recommendation of each. Nothing here is implemented.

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

The test's name is **not** an argument from the test. It is the full name of
the test the runner is executing. A campaign outside a test, or a second
campaign of the same engine in one test, makes the run fail.

### 3.2 How the record leaves the process

The engines stay free of dependencies and of host access (P24, P27, CLAUDE.md
rules 16-17). Each gains one injected seam, of the kind `never-pass` already
uses:

```ts
connectEvidence(sink: (e: PropertyEvidence | FuzzEvidence) => void): void
// may be called once; a second call throws
```

A new package, `typescript/kiln-evidence`, composes them (D-4). Its preload
entry is added to the test argv **by the base-built plugin**, only for
`property` and `fuzz`:

```text
node --import @coding-adventures/kiln-evidence/preload … --test …
```

`--import` runs before any test module, in every test process. The preload
connects both sinks first, takes the current test's name from a once-only seam
in `test-bootstrap`'s runner, and writes through one host file. Test code never
receives the sink. It joins the judge: built from base, a gate path, a judge
source, and part of the engine digest (§5.2 of KILN22).

The preload and the tests must load the **same instance** of each engine, as
`never-pass` requires. A second or vendored copy has no sink, so it records
nothing, and the judge fails for a missing record.

Without the preload (lz77's `BUILD`, until 5b removes it) no sink is connected,
the engines behave as before, and nothing is written.

**Unverified, so the first slice starts with a spike:** that the `file:` links
resolve the preload and the tests to one instance in a staged tree on all three
systems, and that the runner seam gives the right name under node 22.23.5.

### 3.3 Format

One file per test process, in a directory in the action's scratch space that
the plugin names, as `RangeDir` is named for coverage (D-2):
`{tmp}/kiln-evidence/<pid>.jsonl`. One canonical JSON object per line:

```json
{"schema":"kiln-evidence/2","engine":"pbt","test":"s > p","cases":1000}
{"schema":"kiln-evidence/2","engine":"fuzz","test":"s > fuzz target x","iterations":20000,"accepted":4100,"distinct":18000,"codes":["INVALID_TOKEN"]}
```

`codes` is sorted and unique. There are no timestamps, inputs, seeds or thrown
messages (CWE-209). Numbers are integers from 0 to 1,000,000,000,000. There is
**no MAC** (D-3): any key the process can use, code in the process can
recover.

`kp.TestRunResult` gains `Evidence map[string][]byte`, read by the core after
the process group is killed, as `Ranges` is.

### 3.4 Judging, fail closed

The floors, the marker raises and the Warrant code set are applied exactly as
in slice 4b, now to these records. Each row is a failure:

| Condition | Code |
|---|---|
| the directory is absent or unreadable, or holds anything but regular `<digits>.jsonl` files | `evidence-record` |
| a file over 1 MiB, more than 64 files, more than 4,096 records, or a code set over 512 | `evidence-record` |
| a line that is not exactly the schema: unknown or repeated key, wrong type, no final newline, a code outside `[A-Z0-9_]{1,64}` | `evidence-record` |
| a record for a test that is not declared, did not pass, or may not record; an engine that does not match the action | `evidence-record` |
| two records for one test | `evidence-record` |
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

| Head does | In-process emission (recommended now) | Separate process (D-1 b, c) |
|---|---|---|
| lowers `CASES`, or prints a number | **caught** | caught |
| uses its own or a copied engine | **caught** | caught |
| writes the record file with `node:fs` | passes | caught only with OS isolation |
| reads the sink through `node:inspector`, or subverts the runtime | passes | caught only with OS isolation |
| a predicate that returns `true`, a constant generator, a target that never calls lz77 | passes | passes |
| a `run` that throws whichever codes are wanted | passes | passes |
| runs a trivial campaign in the test and the real one elsewhere | passes | passes |
| alters the judge or its report from the runner (§5.4) | passes | caught only with OS isolation |

So, with in-process emission, a floor guarantees:

> Unless test code deliberately writes the record file or subverts its own
> process, then in each declared test the base-built engine made at least N
> calls of a function **head chose**, all passed, and (for fuzz) that function
> returned at least A times and each contract code was thrown.

It does **not** guarantee that the calls exercised lz77 or asserted anything.
What limits that stays as it is: per-action 95% coverage of `src/`, the range
judge, and review of the diff. `never-pass` runs `unit` only.

**This is still not a trust boundary against a hostile author**, and neither
KILN22 nor any report may say it is. What changes is the kind of edit needed: a
false number today is one `console.log` that looks like ordinary test code;
afterwards it is deliberate host access in a test file, which a static rule can
also refuse (D-7).

Two negative controls pin these limits (§6), so the claim cannot drift.

## 5. History check and slice 6

**5b history check.** It counts clean gate reports of `main` over 20 runs and 7
days and does not ask whether the judge changed. So this work does not reset
the count, **unless** a step turns `main` red or unclean, which would restart
it. The order of §7 keeps every step green: the judge accepts the new records
before the package writes them, and requires them only after the package on
base does. A pull request that changes `evidence` rules changes gate paths, so
`retired` and these steps are never in one pull request.

**Slice 6.**

- Precondition added: steps E1-E4 of §7 are on `main`, and `fuzz` declares the
  Warrant contract (owed by slice 4b, D3's two-pull-request plan).
- A run record means "the base gate ran this state traced and passed",
  floors included. The **effective floors** (the higher of the plugin's and the
  marker's) must be written into the action definition in `pilot/run-*.json`,
  so that raising a floor changes the digest. As specified today, a marker
  raise need not change it, and the action could be skipped on a record made
  under the lower floor.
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
| test code calls `connectEvidence` | the call throws; the test fails |
| a failing property, or a campaign with a crash | no record; fails |
| a second campaign in one test; a campaign outside a test | fails |
| evidence file truncated, extra key, repeated key, symlink, directory, oversized, too many | `evidence-record` |
| a record for an undeclared, failed or `unit` test; two for one test | `evidence-record` |
| `iterations` 19,999; a contract code never thrown; a code not in the contract | the matching failure |
| marker raises a floor | the record's digest changes |
| **known gap:** a predicate that only returns `true` | **passes** |
| **known gap:** a test writes a well-formed record itself | **passes** (until D-1 c); if D-7 is taken, the static rule fails it |

## 7. Migration

Each step is one pull request and leaves `main` green. A gate-path step carries
no records and no lz77 change.

| Step | Gate path | Change |
|---|---|---|
| E0 | - | spike of §3.2; nothing merged |
| E1 | yes | `pbt` and `fuzz`: `connectEvidence`, counting, the `run`/`check` target; `test-bootstrap`: the current-test seam |
| E2 | yes | `typescript/kiln-evidence`; the plugin adds the preload when the package takes it, reads the files and judges any record present. Printed records are still required. Also rewords the `movedEvidence` comment (§8) |
| E3 | no | lz77 takes `kiln-evidence` (a `dep:` action) and the new target shape, and keeps its prints |
| E4 | yes | the judge requires engine records and applies the floors to them only. Removing the dependency or action then fails by `evidence-missing` |
| E5 | no | lz77 drops its prints |
| E6 | yes | D-9 and D-7, as decided |
| E7 | two | the `fuzz` contract input (owed to slice 6) |
| later | yes | process split and isolation, if D-1 asks for them |

A second package later adopts E3's shape directly.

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
that a change of case is a rename, which the check does not see (E2); a base
`fuzz` action holding both `s > fuzz target x` and `s > x` is refused on every
change (fails closed; left); and a move **and** rename is still unseen. Engine
records do not close that last one.

## 9. Decisions (owner's call)

**D-1. How far to trust the record.**
a) In-process engine emission (§3). b) Engine in a parent process that drives a
head harness and counts round trips; same user. c) b plus OS isolation
(separate user or sandbox, so head cannot write the parent's records or judge).
**Recommend a**, with §4's wording, before slice 6. b alone costs a protocol
and a new test shape and still leaves the file and the judge writable, so it
buys little. Take c, not b, when a hostile author must be excluded; it is
Linux-first and also answers §5.4.

**D-2. The channel.** a) A file per process under the action's `{tmp}`. b) TAP
diagnostics with a per-run nonce. c) A descriptor or socket held by Kiln.
**Recommend a:** simple, portable, traceable, and like coverage. b puts records
in the stream head prints to. c does not survive `node --test`'s child
processes without more machinery.

**D-3. Integrity.** a) Strict schema and bounds only. b) HMAC with a per-run
key. c) a, plus a cross-check against V8's call counts of named `src/`
functions.
**Recommend a.** b is theatre in one process. c is worth a measurement later;
it is per action, and the raw directory is also writable (§5.4).

**D-4. Where the composition lives.** a) New `typescript/kiln-evidence`.
b) `test-bootstrap` depends on `pbt` and `fuzz`. c) Engines read an
environment variable and write files themselves.
**Recommend a.** b breaks P24. c is ambient authority (rules 16-18).

**D-5. `accepted` and `codes`.** a) The `run`/`check`/`refusal` target, so the
engine classifies. b) The target returns a label the engine tallies. c) Leave
these two printed by the test.
**Recommend a.** c leaves two of the four floors as they are now.

**D-6. A floor on distinct fuzz inputs** (a campaign of one repeated input
passes today). a) None. b) Report `distinct`; set a floor later from measured
values. c) A floor now, say 1,000.
**Recommend b.**

**D-7. Host access in test files.** a) Nothing. b) A base-built scan refuses
`node:` imports, `process`, `eval`, `Function` and dynamic `import` in
evidence tests. c) Run tests under Node's `--permission`.
**Recommend b**, as friction with negative controls, not as a boundary; check
lz77's tests pass it first. Node documents c as experimental and not a defence
against malicious code.

**D-8. Slice 6.** a) May skip `property` and `fuzz` once E1-E4 and E7 are on
`main`. b) Skips everything else, never these two, until D-1 c. c) Waits
entirely for D-1 c.
**Recommend a.** A skip reuses a verdict of equal inputs; it does not widen §4's
gap. b is the choice if a forged verdict should not outlive the pull request's
own run.

**D-9. A printed `kiln-evidence` line after E5.** a) Fail. b) Ignore.
**Recommend a:** no leftover path looks like evidence.
