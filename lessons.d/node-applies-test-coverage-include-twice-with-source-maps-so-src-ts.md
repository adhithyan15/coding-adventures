---
category: Testing & coverage
---

# Node applies --test-coverage-include twice with source maps, so src/**/*.ts alone gives an empty report that passes at 100%

**What went wrong.** A TypeScript package compiled to `dist-test/` and ran
`node --enable-source-maps --experimental-test-coverage
--test-coverage-include=src/**/*.ts` with 95% thresholds. The table was empty,
`all files` read 100.00, and planted coverage drops exited 0.

**Why.** On Node 22.23.5 the include filter is applied to the compiled file's
path and again to the source-mapped path. A pattern that matches only one of
them drops every file, and an empty report meets any threshold.

**Next time.** Pass a pattern for each (`dist-test/src/**` and `src/**/*.ts`).
Always read the coverage table and confirm the source file has a row, and plant
a coverage drop to see the run fail.
