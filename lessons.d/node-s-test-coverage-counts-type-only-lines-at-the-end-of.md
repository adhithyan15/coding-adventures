---
category: TypeScript / JavaScript
---

# Node's test coverage counts type-only lines at the end of a TypeScript file as uncovered

`node --test` with `--experimental-transform-types` reported `cli-builder/src/index.ts` at 70.79% lines
although it holds only exports. The uncovered lines were the trailing `export type` blocks: they are
stripped, and lines after the last emitted statement count as missed. Put type-only exports before
the value exports (or write `export type * from`) rather than excluding the file from a per-file gate.
