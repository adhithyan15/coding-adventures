# TypeScript directed-graph condensation verification receipt

## Candidate and provenance

- Candidate commit: `736608b374709e8b11adad1ead09304359409159`
- Exact candidate tree: `f06e86f3ef5bcbe8ce94ca3ff427e6f235207a12`
- Candidate stack base: `896f26ad7bf4e6c968011e9049e50c396faa6bce` (shallow/grafted locally)
- Live `main` observed at: `5c2f906bcf02ab9be806ea5e8457ee23130c04f5`
- Independent provenance review confirmed all 18/18 tracked blobs in the directed-graph package match the extracted candidate source. Direct live-main source and README checks found no SCC or condensation API.
- The candidate has no merge base with the cached main ref in this checkout. Its base is stale and it needs a current-main restack before any PR.

## Replayed gates

The candidate tree was extracted with `git archive` under `/dev/shm/ts-condensation-review`; the source checkout, index, refs, and `.codex/` were not modified.

- `npm run build`: passed.
- `npm run test:coverage`: passed, 250 tests, 38 suites, 0 failures. Coverage: 98.28% lines, 91.78% branches, 97.89% functions. `TMPDIR=/dev/shm/ts-condensation-review/tmp` was required because the container root filesystem was full.
- Fresh packed consumer: `npm pack` tarball installed into a separate consumer project and compiled with `strict`, `module=NodeNext`, and `moduleResolution=NodeNext`; imports and readonly condensation result types compiled successfully.
- Tarball SHA-256: `4fbd6f119d51334f22ab97a4d7446a79f41021d903c8089a83876cb0f02b5aa1`.
- Logs: `/dev/shm/ts-condensation-review/build.log`, `/dev/shm/ts-condensation-review/coverage.log`, `/dev/shm/ts-condensation-review/consumer.log`.

Independent gate review: PASS. Independent provenance review: PASS.

## Bounded evidence and limits

The test suite checks 4,614 finite graph configurations: empty, one-node loop-free, two-node loop-free, all three-node digraphs including loops, and all four-node loop-free digraphs. It uses an independent Floyd–Warshall mutual-reachability partition oracle, checks the exact deduplicated crossing-edge set, checks quotient acyclicity with Kahn's algorithm, and checks quotient reachability. Additional checks cover 240 seeded edge mutations, deliberately incorrect quotient edge and SCC partition controls, and 12,000-node chain/cycle inputs.

This is bounded exhaustive evidence for the stated finite model plus seeded and deep operational cases. No SAT solver or general proof was run; the 12,000-node tests do not establish exhaustive correctness for unbounded graph sizes. The candidate still requires a current-main restack. No push or PR was made.
