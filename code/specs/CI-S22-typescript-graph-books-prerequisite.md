# CI-S22: TypeScript Graph Books guard before shard migration

Issue: #24520. Base: `origin/main@c1929fc4d83ce06c3659d2fad00028ac75413497`. The queued TypeScript Graph worker traversal branch `warehouse/typescript-graph-worker-traversal-reads-stack@88ed2a71747d8a302047f88781cd3e4f2ec4f999` replaces its tracked `CHANGELOG.md` with ranked `CHANGELOG.d` shards. This prerequisite is independent of that branch and must be releasable while main still tracks the monolith.

## Contract

- Add the literal TypeScript Graph `CHANGELOG.d/*.md` entry to Books' append-only deletion guard. Existing guarded paths and behavior remain intact.
- Reject a tracked TypeScript Graph `CHANGELOG.md` **only after** Git tracks that graph's own `CHANGELOG.d/_meta.md`. A current-main monolith without tracked shard metadata remains valid. A reintroduced aggregate after migration fails. Git index identity, not filesystem existence, decides the state; unexpected `git ls-files` errors fail closed.
- The Graph shard plan and floor remain owned by its worker migration. Do not add the worker's plan to current main or weaken existing floors. Existing default floor applies once the plan arrives; add a per-path floor only if a measured migration requires one.
- Keep this prerequisite narrow. It does not copy unmerged worker commits or trigger optional build-tool port jobs merely because the workflow and tests changed.

## Verification

1. Static tests pin one whole-line append-only glob, conditional metadata gate and absence of an unconditional Graph monolith argument.
2. A replayable Linux temporary-index control must pass with main's monolith-only state, pass with only the migrated shard metadata tracked, and reject a reintroduced tracked aggregate. An unrelated graph's shard metadata must not activate this one.
3. On a disposable worker integration, the full doc-shard suite must pass with this prerequisite and fail the specific Books guard without it. Run CI-S20, source boundary, corpus, and the normal Go plan; report selected but unrun hosted jobs honestly.
4. Review the exact final clean tree and history before CI-S19 warehouse push. The warehouse branch stays on main, ahead of the worker migration, and is queued as its prerequisite after remote verification. Hosted CI remains unproven until the coordinator lands it.
