# @coding-adventures/fuzz

Standalone, zero-runtime-dependency TypeScript Level 2 coverage-guided fuzz testing engine with deterministic mutator algebra, 65,536-bit bitmap coverage tracking, and crash deduplication (VER06).

## Features

- **Zero Runtime Dependencies**: Strict `"dependencies": {}` guarantee.
- **Deterministic Mutator Algebra**: Bit flip, byte flip, byte arithmetic, boundary values, block deletion, insertion, duplication, and cross-seed splicing.
- **Coverage Feedback**: 65,536-bit (`COVERAGE_MAP_SIZE`) bitmap (`CoverageBitmap`) with hit detection and cumulative merging.
- **Corpus & Power Scheduling**: Dynamic energy allocation based on edge novelty and input length ($E \propto (1 + \text{new}/\text{total}) / \sqrt{L}$).
- **Crash Deduplication**: Normalized stack trace hashing via 64-bit FNV-1a crash signatures.
- **Crash Minimization**: Multi-phase input reduction (recursive chunk deletion with halving chunk sizes, followed by byte zeroing).
- **Closed Failure Vocabulary**: Strict classification (`fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic`).
- **Privacy-Preserving TAP**: Emits anonymized TAP failure reports without leaking raw input payloads. Arguments are reduced to a small alphabet, so none can forge a TAP line.
- **Honest reports**: `triage` and `mutation` ledgers count every `pass`, `crash`, `timeout` and `oom`; `report.clean` is true only if a supplied seed and at least one mutant ran and everything passed.
- **Bounded records**: at most `MAX_RECORDED_CRASHES` (1024) distinct signatures are kept; further crash outcomes are counted in `unrecordedCrashOutcomes`.
- **Bounded record size**: a record keeps the first 64 frames (256 code units each, as is `kind`), and at most 1 MiB of input, 32 MiB across all records; `inputOmitted` marks a record whose input did not fit. `crashSignature` hashes the same bounded details (VER06b §9.2).
- **Seed budget**: initial seeds are typed arrays of at most 1 MiB each and 16 MiB together, checked before the first target call. A `seed` option is a bigint or a safe integer.

`fuzzTarget` minimises each retained crash after the mutation loop, spending at
most `maxMinimizeCalls` target calls (default 1000, 0 turns it off) across all
records. `report.minimization` accounts for those calls; if its `calls` reached
the limit, some inputs may not be fully reduced (VER06b §9.4).

## Installation

```bash
npm install @coding-adventures/fuzz
```

## Quick Start

```typescript
import { fuzzTarget, CoverageBitmap } from "@coding-adventures/fuzz";

const report = fuzzTarget([new Uint8Array([0x01, 0x02])], { maxIterations: 500 }, (input, cov) => {
  if (input.length >= 4 && input[0] === 0xde && input[1] === 0xad) {
    cov.recordEdge(42);
    if (input[2] === 0xbe && input[3] === 0xef) {
      return { status: "crash", kind: "AssertionError", frames: ["main"] };
    }
  }
  return { status: "pass" };
});

console.log(`Executed ${report.iterations} iterations, found ${report.crashes.length} crashes, clean=${report.clean}.`);
```

## Coverage

`BUILD` and `npm test` require every file in `src/` to reach 95% of lines and 95% of branches
on its own, not only in total. `tests/coverage_gate_core.mjs` judges the lcov
report as a pure function, with its negative controls in
`tests/coverage-gate.test.ts`. `tests/coverage_gate.mjs` is the only part that
reads files; it is a hand-written bridge, to be generated from Warrant
capability contracts. `BUILD_windows` runs the same gate.

## Specification Conformance

Conforms to VER06 and passes all 25 canonical test vectors in `code/specs/fixtures/fuzz-v1/cases.json`.
