# KILN23 — Engine-emitted evidence records (amends KILN22)

**Status:** the decisions of §9 are **DECIDED (by the coordinator,
2026-12-28)**. One point of D-8 needs a further answer (§9.1). Nothing here is
implemented. The spike E0 (§7) comes first and gates everything else.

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

A new internal package, `typescript/kiln-evidence`, composes them (D-4). It may
not add any npm dependency: it depends only on `pbt`, `fuzz` and
`test-bootstrap` by `file:` link, with nothing from the registry at run time.
Building it needs the compiler, so it carries only the build-time
`devDependencies` that the other `dep:` packages carry, at the same locked
versions. Its preload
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

**Unverified, so the spike E0 comes first and gates every other step:**

| E0 must show | If it fails |
|---|---|
| in a staged tree, on all three systems, the `file:` links give the preload and the tests one instance of each engine | the preload design is withdrawn. Proposed instead: `kiln-evidence` re-exports the engines and tests import them from it, so there is one resolution path. That is spiked and §3.2 amended before E2 |
| under node 22.23.5 the runner seam gives the full name of the running test | proposed instead: `test-bootstrap` wraps every test body, as `never-pass` does, and the wrapper supplies the name. Spiked the same way |

If a fallback fails too, no later step starts: the floors stay advisory, §5's
precondition is not met, and slice 6 does not skip `property` or `fuzz`. The
spike's result, either way, is written into this section before E1.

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

**The reader refuses** (D-2), before the judge sees any bytes, an evidence
directory or file that is a symbolic link, a file that is not a regular file, a
file or directory not owned by the user running Kiln, and anything over the
size bounds of §3.4. It opens without following links and checks the type,
owner and size on the open file, so nothing can be swapped between check and
read. The bounds are applied while reading, not from the stated size alone.
"Owner" is the user id on Linux and macOS and the owner SID on Windows. A host
that cannot establish it fails. The owner check does not stop head code, which
runs as that same user.

### 3.4 Judging, fail closed

The floors, the marker raises and the Warrant code set are applied exactly as
in slice 4b, now to these records. Each row is a failure:

| Condition | Code |
|---|---|
| the directory is absent or unreadable, or holds anything but regular `<digits>.jsonl` files | `evidence-record` |
| the directory or a file is a symbolic link, or is not owned by the user running Kiln | `evidence-record` |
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

| Head does | In-process emission (D-1 a) | Separate process (D-1 b, c) |
|---|---|---|
| lowers `CASES`, or prints a number | **caught** | caught |
| uses its own or a copied engine | **caught** | caught |
| writes the record file with `node:fs` | the D-7 scan refuses the plain form; a disguised one passes | caught only with OS isolation |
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

**This is friction under CLAUDE.md rule 19 (defence in depth). It is NOT a
trust boundary against a hostile author**, and neither KILN22 nor any report may
say it is. What changes is the kind of edit needed: a false number today is one
`console.log` that looks like ordinary test code; afterwards it is deliberate
host access in a test file, which the D-7 scan also refuses in its plain forms.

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

- Precondition added: steps E2-E5 and E8 of §7 are on `main` (E8 is `fuzz`
  declaring the Warrant contract, owed by slice 4b, D3's two-pull-request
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
- A skip needs a record produced on `main`; a record from a pull-request run
  never enables one (D-8, and see §9.1).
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
| a link or another user's file in place of an evidence file or directory (fake host) | `evidence-record` |
| a test imports `node:fs`, and no allowlist entry covers it | the D-7 scan fails |
| an allowlist entry without a reason | the scan fails |
| a run record without the effective floors, or with lower ones | refused; nothing skipped |
| a record from a pull-request run matching the digest | nothing skipped |
| **known gap:** a predicate that only returns `true` | **passes** |
| **known gap:** a test reaches the file system in a form the scan does not see and writes a well-formed record | **passes** (until D-1 c) |

## 7. Migration

E0 is first and gates everything else. Each later step is one pull request
(E8 is two) and leaves `main` green. A gate-path step carries no records and no
lz77 change.

| Step | Gate path | Change |
|---|---|---|
| E0 | - | spike of §3.2; nothing merged but its result in this file |
| E1 | yes | the D-7 scan, **reporting only**, run over lz77's tests and the engines' own tests (`pbt`, `fuzz`, `test-bootstrap`). Each exception becomes an explicit allowlist entry (file, construct, reason) held by the base-built scan. No pattern or directory entries |
| E2 | yes | `pbt` and `fuzz`: `connectEvidence`, counting, the `run`/`check` target; `test-bootstrap`: the current-test seam |
| E3 | yes | `typescript/kiln-evidence`; the guarded reader; the plugin adds the preload when the package takes it, and judges any record present. `distinct` is reported (D-6). Printed records are still required. Also rewords the `movedEvidence` comment (§8) |
| E4 | no | lz77 takes `kiln-evidence` (a `dep:` action) and the new target shape, and keeps its prints |
| E5 | yes | the judge requires engine records and applies the floors to them only. Removing the dependency or action then fails by `evidence-missing` |
| E6 | no | lz77 drops its prints |
| E7 | yes | a printed line fails (D-9); the D-7 scan **enforces** |
| E8 | two | the `fuzz` contract input (owed to slice 6) |

A second package later adopts E4's shape directly.

### 7.1 Open follow-ups

Recorded here; no GitHub issue has been filed for them yet.

| Follow-up | From | State |
|---|---|---|
| Process split **with** OS isolation: the engine in a parent that head cannot write to, under a separate user or sandbox. Isolation goes straight to this; the split without isolation is not to be built | D-1 | open |
| Measure the V8 call-count cross-check (how often it would fire, what it costs, what it misses) | D-3 | open |
| Set a floor for distinct fuzz inputs from the reported values | D-6 | open |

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
| D-1 | How far to trust the record | **a**: in-process engine emission (§3), before slice 6 | b: engine in a parent process, same user. c: b plus OS isolation | Friction under CLAUDE.md rule 19, not a trust boundary against a hostile author (§4). When isolation is needed it goes straight to **c**, never b. c is an open follow-up (§7.1) |
| D-2 | The channel | **a**: a file under the action's `{tmp}` | b: TAP diagnostics with a nonce. c: a descriptor held by Kiln | The reader refuses a symlink, a non-regular file and a file not owned by the run's user, and enforces size bounds (§3.3) |
| D-3 | Integrity | **a**: strict schema and size bounds | b: HMAC with a per-run key | c (V8 call-count cross-check) is a measured follow-up (§7.1) |
| D-4 | Where the composition lives | **a**: new internal package `kiln-evidence` | b: `test-bootstrap` depends on the engines (breaks P24). c: engines read the environment (ambient authority) | It may not add any npm dependency (§3.2) |
| D-5 | `accepted` and `codes` | **a**: the engine classifies, through `run`/`check`/`refusal` | b: the target returns a label. c: keep printing them | |
| D-6 | Distinct fuzz inputs | **b**: report now, set a floor later | a: nothing. c: a floor now | |
| D-7 | Host access in test files | **b**: a base-built scan refusing `node:` imports, `process`, `eval`, `Function` and dynamic `import` | a: nothing. c: Node's `--permission` | Friction only. First measure lz77's and the engines' own tests against it; each exception is an explicit allowlist entry with a reason (E1) |
| D-8 | Slice 6 | **a**: `property` and `fuzz` may be skipped once E2-E5 and E8 are on `main` | b: never skip those two until D-1 c. c: slice 6 waits for D-1 c | A skip applies only when the inputs digest, which includes the effective floors (§5), matches a record produced on `main`. Records from pull-request runs never enable a skip |
| D-9 | A printed `kiln-evidence` line after the cutover | **a**: it fails | b: ignore it | |

### 9.1 One point of D-8 still to be settled

D-8's condition does not fit KILN22's records as specified, and this amendment
does not resolve it silently. In KILN22 every record is **added by a pull
request** and accepted because that pull request's gate ran the state (§7.2);
push runs on `main` write none, and P4 makes the committed log the only record
across runs.

| Reading of "a record produced on `main`" | Consequence |
|---|---|
| X: a record already on base, that is, merged to `main`; never the judged pull request's own | KILN22 §6 and §7.2 rule 4 already do this. No new mechanism. The record was still first proven by a pull-request run |
| Y: a record made by a gate run of `main` itself | needs a new record source (for example push-run artifacts, read as the history check reads reports), and changes P4 and §7.2 |

**Recommendation: X**, if it is what was meant. **Until it is answered, the
stricter Y holds**, and since the condition is worded for skipping in general,
for every action: no such record exists, so slice 6 skips nothing. That fails
closed and blocks nothing before slice 6. The answer should also say whether
the condition covers every action or only `property` and `fuzz`.
