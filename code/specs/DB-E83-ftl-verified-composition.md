# DB-E83 — Assemble verified Go FTL packages and fixture inputs

Assemble the reviewed NAND controller slices on the shared fixture
routing branch before routing the remaining FTL inputs. The full
branch already has the copy-aware victim and controller tests. A
wholesale directory replacement from an older verified branch would
remove `copy_aware_selection_test.go`. Apply reviewed changes by their
scoped commits and retain the later copy-aware behavior and evidence.

Use the erase-budget package with its wide-state fuzz improvements at
`a02a821fc6a`, the allocation ledger and downstream planner integration
at `eaa17bc2e4f`, the planner changes at `eaa17bc2e4f`, and the host-write
fence change at `0f1fea7693b`. Preflight on `b9465e3eb7b` accepted both
scoped planner and controller patches. The Windows relocation recipe
already matches the verified CMD repair and can be reused. Keep the
previously reviewed factory-defect Windows command list.

Import the exact new `ftl-erase-budget.json`,
`ftl-allocation-retirement.json` and `ftl-retirement-drain-plan.json`
vectors. Register the erase-budget reader through DB-E72. DB-E77 adds
the ledger's own exact input and its additional exact factory vector.
DB-E79 appends a second exact input to the planner's existing rule.
Preserve every included source, fixture command and exact prior reader.

Run both native command lists for the planner, relocation, erase budget
and retirement ledger. Run the existing copy-aware integration tests,
model and mutation checks, and a real Go build-tool topological sort
and Kiln export for the combined package graph. Verify that the page map
precedes the planner and controller, which precede the policy and ledger
consumers. Check each vector's selection and direct-key isolation.
Regenerate both registry projections, framed pins and census from the
actual assembled revision, then run the standard polyglot checks.

The assembled revision also includes the verified device planning
call from `cb66f9a15f7` and ledger block fence from `327377af6b8`.
Their source bytes match the admitted revisions. The earlier
copy-aware test source and both accepted Windows command lists
have identical bytes before and after assembly.

Both native command lists for all four packages ran on Linux.
The planner, relocation, budget and ledger passed at 100%, 96.4%,
100% and 96.1% statement coverage, respectively. All 35 mutation
controls reproduced their expected witnesses. The actual 5,950
package graph resolves the eleven-package dependency closure on
Linux, macOS and Windows. Its Linux export has 5,949 step lists.

## Exact fixture routing

The erase budget receives its one vector. The ledger receives its
retirement vector and the factory bad-block vector. The planner keeps
its original evacuation fixture and receives the readable retirement
fixture. The factory package retains its single original input. The
real graph confirms direct isolation and no wildcard inputs for all
five paths. Direct fallback-key, exact selection, deletion and
adjacent-file witnesses pass.

The canonical boundary now contains 55 rules, 71 input registrations,
62 distinct paths, 575 exact roots, 577 scopes and 599 authorizations.
Its framed SHA-256 is
`ed4e37072b5de18bd9f2f97abb5c506a73dfd766abf73c98b848eb3845ea0f96`.
The raw canonical file SHA-256 is
`34d48bc18631dfefc8f253309f202b8822a69ddebc7e14a072671704b3c1ffa1`.
Both projections and all digest pins match. No existing media
fixture changed bytes.

Full Go build-tool and vet, C# 163, Swift 97, Python 127, and
corpus validation over 328 files passed. Native macOS and
Windows command execution is pending.
