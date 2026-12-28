# TypeScript directed-graph SCC and condensation current-main port

## Source and provenance

- Final feature commit before this receipt/backlog update: `b11affb83ba3916ee6526ba7f3af601f69047ec7`, parent `edc29e3be1c926fbba2260e4cce541fbfc1bb04e` (live `origin/main` rechecked immediately before port completion).
- The original reviewed source candidate was commit `736608b374709e8b11adad1ead09304359409159`, tree `f06e86f3ef5bcbe8ce94ca3ff427e6f235207a12`. Its SCC layer came from `54d6d28a94`, condensation API/docs/tests from `4f7461adf5`, and the 12,000-node cycle regression from `736608b374`.
- The live `main` advanced from `bdb0cb8344e0f777fefaddc9c491a216aad4f32` to `edc29e3be1c926fbba2260e4cce541fbfc1bb04e` during the task. `git diff --name-only bdb..edc` showed no overlapping paths in the directed-graph package, moved test CLI, or condensation spec. The feature commit was rebased onto `edc29e3`; its resulting source diff contains only the 15 feature paths plus this later receipt/backlog documentation.
- The iterative Kosaraju partition retains the candidate semantics: deterministic JavaScript code-unit order, singleton isolates, and iterative traversal. The quotient maps each node to its component index, deduplicates crossing pairs, removes internal edges, sorts pairs, and freezes the result, nested components, and edge tuples. Current-main adjacency maps are read only. Current Map-backed metadata, hardened errors, collision-safe storage, rendering defenses, and explicit source list were retained.
- Test coverage moved into `code/programs/typescript/directed-graph-test-cli/tests/graph.test.ts`. Its exhaustive quotient oracle covers 4,614 directed graphs (all loop-free graphs through four nodes plus all three-node graphs with loops), alongside seeded mutations, invalid partition/edge controls, and 12,000-node chain and cycle cases. Test imports and the coverage entry hook use relative source paths so the published package export can remain the built root entry point.

## Bounded verification

- Exact package `BUILD`: passed; source list matches `src/`; `tsc` build passed.
- Exact moved test CLI `BUILD`: passed; strict typecheck and all 308 tests passed. Coverage measured all four package files; every file met 95% line and branch bars. `graph.ts`: 100.00% lines, 99.32% branches. Aggregate: 100.00% lines, 99.71% branches.
- Fresh packed package installed into a strict TypeScript NodeNext consumer. `tsc` passed and runtime printed `alone|alpha,beta`; the fixture checked the readonly condensation type, component result, and runtime freezing. Tarball SHA-256: `5f3dfbd89669c891642ad599c1105f51042959490ff7127b1353bbfd5437e9b0`.
- `git diff --check` passed. Stale test CLI README import claims were corrected; the README now describes source-relative imports and coverage.
- Root and package `tsconfig.json` plus repository boundary files were unchanged. The explicit package source-list gate passed. `sync-boundary --check` is not applicable to changed root membership; an exploratory check in the sparse checkout was unavailable because generated Go and Haskell registry source files were not checked out. No boundary data was modified.

## Resource and operational notes

- The isolated checkout is under `/dev/shm/ts-condensation-port`; free space remained about 4.6 GiB, above the 250 MiB floor. Root filesystem had no available space.
- An early coverage attempt failed because Node could not create its default `/tmp/node-coverage-*`; the exact final test CLI BUILD passed with `TMPDIR=/dev/shm/ts-condensation-tmp`. Npm cache was redirected under `/dev/shm`.
- Before isolation was clarified, the task source repository's `refs/remotes/origin/main` was shallow-fetched from `2babe78508` to `bdb0cb8...`. No source files, checkout state, or `.codex` caches were changed. A direct clone in `/dev/shm` initially attempted a default checkout; it was then made clean and sparse before implementation.
- Independent review passed algorithm, package and gate review. The reviewer requested a README correction, which was applied; root then reported final independent review PASS. The port is tracked in PR #23913. This receipt records bounded local evidence only; the PR is the source of truth for hosted CI and merge state.
