# Graph DS/VER status reconciliation — 2026-12-29

## Source and method

The four status rows below were checked against
`origin/main@625459e45b2a7abb5336b0d571b3585476303be6`, exact remote
warehouse refs, GitHub PR merge records, and commit ancestry. This is a
metadata correction and a newly discovered selector follow-up; no package
source, tests, release artifacts, or CI workflows changed. The four corrected
existing status rows are `DS-GRAPH-GO-EDGES-PARITY`,
`DS-GRAPH-RUST-WEIGHTS`, `VER-TS-GRAPH-RESTACK-LOCAL`, and
`VER-TS-GRAPH-CONDENSATION-PORT`. The new P1 row is
`VER-CI-DOCS-SUITE-SELECTOR`.

| Item | Verified evidence | Correct status |
|---|---|---|
| Go finite `Edges()` parity | `warehouse/go-graph-edges-parity-latest-main@d04c5d02dd0218e50c74989b1b83401cb4c3a86b` has reviewed implementation parent `33bd1a960b618f4dd70e8ac981e6be53158ce15c`; that implementation is not an ancestor of current main. Its verification receipt exists on that warehouse branch rather than current main. The exact warehouse head had no open PR in the read-only PR query. | Durable warehouse, PR held. Non-finite edge ordering remains a distinct follow-up. |
| Rust weight guard | #20222 merged at `738e724a27fc7a36bafc621b8e9cd868950650b2`, which is an ancestor of current main. The reviewed warehouse metadata head `191cd00fb54451dbba46ce0fc49de2d838aebe9e` records the same merged profile. | Done and merged. |
| TypeScript graph coverage restack | #23793 merged at `19ef7fad40906c66b2cd95bb830472e4bd8bc62b`, an ancestor of current main. Its old ready-local branch pin `958eccd61546c87d83696519176e8bdb18c8dfcb` is historical. | Done and merged; the bounded local receipt remains the evidence for its verification claims. |
| TypeScript SCC condensation port | #23913 merged at `3631bffdd60317d5a6f0fc61cdc96b4b4a5acf64`, an ancestor of current main. | Done and merged; the local quotient-oracle/consumer receipt does not claim package publication. |

## Local checks

A disposable full-tree simulation of this docs-only diff at commit
`d4588244e2694dbe105f163df60c3304fc93b484` (tree `19c8a36c`)
ran the normal validated Go plan against the pinned main. The plan log SHA-256
is `fb950a12d33f36532c0e9eca25817fb943453a1d0ed02f2a5f318150a4cf13a7`:
Orphan validation passed; 6,536 packages were discovered and 62 were affected through `code/specs`
source closure. The selected special jobs were `build-linux-os-suites`,
`build-windows-os-suites`, and `forme-release-platform`; neutral/Java/Kotlin/Dart
build-tool conformance and neural conformance were not selected. Boundary and
corpus checks passed (210 cases, 328 files). These are plan selections and
local checks, not executed BUILD jobs, hosted CI results, or a native Windows
run.

The three selected suite/platform jobs are a P1 pre-PR selector follow-up,
`VER-CI-DOCS-SUITE-SELECTOR`. `VER-BACKLOG.md` is intentionally an input to
`products-site`; reverse-prerequisite closure then reaches the suites, whose
affected-package clauses select these jobs for this docs-only diff. A scoped
fix must preserve real dependencies: a docs-only negative control should leave
these jobs unselected, while a real suite-dependency positive control must
select them. The current plan is a discovery, not evidence that any of those
BUILD jobs executed or that their selection can simply be disabled.

## Priority after correction

Of these four rows, Go finite `Edges()` parity is the only unmerged delivery
item and remains a release queue dependency. Its separate non-finite ordering
follow-up is not implied complete. Rust weights and both TypeScript graph
items leave this local implementation queue. The next bounded local graph
preparation should address the Java concurrent graph's mutable-property
ownership contract on a local stack rooted at the independently verified
`warehouse/java-graph-edge-identity-latest-main@c00fdc99218ff1fd26fab10cd578cdd26ea6906f`,
even while its merge waits. That fix is not present on this main source pin.
This ranking does not authorize a PR or assert hosted CI status.

The checks above confirm refs, merge state, and ancestry only. They do not
rerun the historical package tests or convert a warehouse branch into a
merge or public release.

Independent review passed on the exact staged docs tree
`69a916fc4d125aeeeb80a871f404140db91c3f81`. The warehouse commit,
remote upload, and remote verification are pending at this receipt revision.
