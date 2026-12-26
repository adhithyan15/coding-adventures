# @coding-adventures/pbt

Standalone, zero-runtime-dependency TypeScript Level 2 property-based testing engine with generator algebra, integrated shrinking, and deterministic replay (VER05).

## Features

- **Zero Runtime Dependencies**: Strict `"dependencies": {}` guarantee.
- **Generator Algebra**: Monadic combinators (`map`, `filter`, `flatMap`, `list`, `oneOf`, `tuple`, `constant`, `integer`, `bytes`, `bool`, `u8`, `u64`).
- **Integrated Shrinking**:
  - `shrinkInt`: Euclidean division binary search with linear fallback.
  - `shrinkList`: 3-phase reduction (bisection, deletion, element-wise integer shrinking).
  - `shrinkBytes`: Multi-phase byte sequence reduction.
- **Deterministic Replay**: SplitMix64 PRNG with isolated sub-seed derivation ensuring reproducible counterexamples.
- **Closed Failure Vocabulary**: Strict classification (`property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic`).
- **Privacy-Preserving Reporting**: In CI mode the report gives only the iteration and the shrink step count: no counterexample, no digest of it, and no thrown text. Those two numbers are still a small channel (VER05a §6.7).
- **Injected CI mode**: the library reads no environment variable. Only an own `isCi: false` shows counterexamples; if the option is absent they are redacted. Decide at your boundary, for example `{ isCi: Boolean(process.env.CI) }`.
- **Own options only**: an inherited option (a polluted `Object.prototype`, or a getter on a class prototype) is ignored.
- **Raw text outside CI**: with `isCi: false`, `verdict.message` holds thrown text unescaped. Sanitise it before writing it into TAP or another line-oriented format.

## Installation

```bash
npm install @coding-adventures/pbt
```

## Quick Start

```typescript
import { Gen, assertProperty } from "@coding-adventures/pbt";

// Define a property using generator algebra
assertProperty(
  Gen.list(0, 50, Gen.integer(-1000, 1000)),
  (nums) => {
    const rev = [...nums].reverse().reverse();
    return rev.every((val, idx) => val === nums[idx]);
  },
  { numTests: 200, seed: 12345n }
);
```

## Coverage

`BUILD` and `npm test` require every file in `src/` to reach 95% of lines and 95% of branches
on its own, not only in total. `tests/coverage_gate_core.mjs` judges the lcov
report as a pure function, with its negative controls in
`tests/coverage-gate.test.ts`. `tests/coverage_gate.mjs` is the only part that
reads files; it is a hand-written bridge, to be generated from Warrant
capability contracts. `BUILD_windows` runs the same gate.

One branch in `src/pbt.ts` cannot be reached: the divide-by-zero guard in the
private `divEuclid`, which is only ever called with a divisor of 2.

## Specification Conformance

Conforms to VER05 specification and passes all 25 canonical test vectors in `code/specs/fixtures/pbt-v1/cases.json`.
