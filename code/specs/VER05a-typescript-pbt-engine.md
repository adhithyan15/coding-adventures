# VER05a — TypeScript Property-Based Testing Engine

**Parent:** [VER00 §7.2, §7.3](VER00-verified-shipping-program.md), [TF00](TF00-portable-test-framework.md), [TF01](TF01-bootstrap-harness.md), [TF01a](TF01a-typescript-test-bootstrap.md), [VER05](VER05-property-engine.md).

This specification defines the TypeScript implementation of the Level 2 Property-Based Testing (PBT) engine within `@coding-adventures/test-bootstrap`.

It delivers **VER-P031**: a deterministic, zero-dependency property engine providing generator algebra (`Gen<T>`), integrated shrinking preserving invariants, deterministic `SplitMix64` PRNG replay with isolated sub-seeds, execution of the canonical `pbt-v1` conformance corpus (25 cases), and closed failure vocabulary reporting (`property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic`).

---

## 1. Architecture and Placement

Positioned at Level 2 in the verification hierarchy, the TypeScript property engine builds upon the Level 0 harness (`@coding-adventures/test-bootstrap`) and Level 1 matchers:

```text
┌────────────────────────────────────────────────────────┐
│ Property Test Execution (assertProperty)              │
└──────────────────────────┬─────────────────────────────┘
                           │
        ┌──────────────────┴──────────────────┐
        ▼                                     ▼
┌─────────────────────────────┐ ┌─────────────────────────────┐
│ Generator Algebra (Gen<T>)  │ │ Integrated Shrinker         │
│ - Primitive: bool, u8, u64  │ │ - Binary bisection          │
│ - Bounded integer: [min,max]│ │ - Linear step               │
│ - Bytes, strings, lists     │ │ - Length minimization       │
│ - map, filter, oneOf        │ │ - Element-wise reduction    │
└──────────────┬──────────────┘ └──────────────┬──────────────┘
               │                               │
               └───────────────┬───────────────┘
                               ▼
            ┌────────────────────────────────────┐
            │ Deterministic PRNG & Sub-Seeds:    │
            │ - SplitMix64 (TF01 §5.1)           │
            │ - sub_seed(seed, property_id)      │
            └────────────────────────────────────┘
```

---

## 2. Generator Algebra (`Gen<T>`)

Generators construct strongly-typed candidate inputs from deterministic random draws:

1. **Primitive Generators**:
   - `Gen.bool()`: Uniform boolean (`bounded(2) == 1`).
   - `Gen.u8()`: Unsigned 8-bit integer (`0..255`).
   - `Gen.u64()`: Unsigned 64-bit integer (`0..2^64-1`, `bigint`).
   - `Gen.integer(min, max)`: Uniform `bigint` over `[min, max]` using rejection sampling.
   - `Gen.bytes(minLen, maxLen)`: Byte buffer `Uint8Array` of random length.
2. **Combinators**:
   - `gen.map(f)`: Maps candidate $v$ to $f(v)$.
   - `gen.filter(pred, maxRetries)`: Filters candidate values; if `maxRetries` (default 100) is exceeded, emits `property-exhausted`.
   - `Gen.list(minLen, maxLen, elemGen)`: Variable-length array of generated elements.
   - `Gen.oneOf(...gens)`: Uniform selection between generators.

---

## 3. Integrated Shrinking Protocol (VER05 §4)

Counterexamples are reduced to minimal canonical witnesses:

1. **Integer Shrinking (`shrinkInt`)**:
   - Immediate test of target value $T$ (default 0 or boundary).
   - Binary bisection step: midpoint candidate $(current - T) / 2$.
   - Linear step: decrement/increment towards $T$ by 1.
   - Strictly respects `[min, max]` refinement boundaries.
2. **List Shrinking (`shrinkList`)**:
   - Phase 1: Test empty list `[]`.
   - Phase 2: Binary split reduction (left half, right half).
   - Phase 3: Single-element deletion from right to left.
   - Phase 4: Element-wise shrinking from left to right.
3. **Bytes Shrinking (`shrinkBytes`)**:
   - Byte sequences shrink identically to sequence lists targeting byte `0x00`.

---

## 4. Closed Failure Vocabulary & Reproducibility

Extending TF01 §6, all property evaluation outcomes map to closed failure IDs:
- `property-counterexample`: Property was falsified; minimal witness found.
- `property-exhausted`: Precondition filter rejected all candidates within retry budget.
- `property-timeout`: Evaluation step budget exceeded.
- `property-panic`: Uncaught exception escaped during property evaluation.

---

## 5. Conformance Verification

The implementation is verified against the canonical `pbt-v1` suite (`code/specs/fixtures/pbt-v1/cases.tfv` and `cases.json`):
- All 25 conformance cases must pass.
- Falsification suite validates that invalid or corrupted properties fail as expected.
- Zero external runtime npm dependencies (`"dependencies": {}`).

---

## 6. The standalone `@coding-adventures/pbt` package (#22716)

`code/packages/typescript/pbt` carries the same engine as a package of its own.
The contract below is for that package. The copy inside `test-bootstrap` is not
changed by it.

### 6.1 CI mode is injected, never read

The library reads no environment variable and no other ambient host state. The
caller decides VER05 §5.2 disclosure with `PbtOptions.isCi`, and does so at the
application boundary (for example `isCi: Boolean(process.env.CI)`).

| `isCi`            | counterexample and thrown text |
|-------------------|--------------------------------|
| `false`           | shown                          |
| `true`            | redacted                       |
| absent, or any other value | redacted              |

Only an **own** `isCi` property that is the boolean `false` discloses. An
inherited one (for example a polluted `Object.prototype.isCi`) is ignored.
A caller who forgets the option loses
detail; it never leaks an input into a public log.

### 6.2 `numTests`

`numTests` is 100 when absent. Otherwise it must be a safe integer of at least
1. Zero, negatives, fractions, `NaN`, `Infinity`, strings, booleans and `null`
give a `property-exhausted` verdict that names the rule, and neither the
generator nor the property is called. This extends VER05 §7.1 item 1.

### 6.3 A verdict for every thrown value

`checkProperty` returns a verdict whatever a generator or property throws,
including a value whose prototype lookup, `message` or string conversion itself
throws. Outside CI mode such a value is described as
`[unprintable thrown value]`.

### 6.4 The shrink step count

The count is the shrinker's word, so it is bounded before it is printed: a safe
integer is clamped to `[0, maxShrinkSteps]`, and anything else prints as 0. A
`maxShrinkSteps` that is not a non-negative safe integer counts as the default,
1000, for this purpose. The bound narrows, but does not close, what a hostile
shrinker could encode in the number. A `maxShrinkSteps` getter that throws does
not escape `checkProperty`: shrinking runs with the default, 1000.

### 6.5 Options are own properties only (#22723)

Every option (`numTests`, `seed`, `maxShrinkSteps`, `isCi`) is read only when it
is an **own** property of the options object. An inherited value is treated as
absent and the default applies, so a polluted `Object.prototype` cannot set or
widen an option. The same rule means a getter defined on a class prototype is
not seen; pass a plain object. `maxRetries` is declared but `checkProperty`
never reads it (retry budgets live in `Gen.filter`).

All four are read before the property first runs, each exactly once, so a
property cannot change the limits of its own run. The own-property check uses
`Object.hasOwn` as captured when the module loads.

Tests cover the capture without patching a global (CI-S16 R2): the option
reader is built by `createOptionReader` over a frozen record, so a fake
`hasOwn` can be passed in, and the production record is compared with the
original.

### 6.6 The CI report carries no digest (#22723)

In CI mode the counterexample message is exactly:

```text
property falsified after <iteration> iterations (shrunk in <steps> steps)
```

Earlier versions appended `repro-fnv`, an unkeyed 64-bit FNV-1a of
`iter;steps;shrunk`. A small input domain could be recovered from it by trying
every value, so it has been removed. In CI mode the counterexample is now never
serialised at all.

This is a deliberate divergence from VER05 §5.2, which asks for a content hash
of a reproducer bundle. That hash only helps if the bundle is stored privately
(no such store exists), and it is safe only if it is keyed. A keyed digest needs
a secret random key, which is a capability the caller would have to inject. It
can be added later as an injected function; the library itself must not reach
for randomness or `crypto`. Reproduce a CI failure by running locally with the
same seed and `isCi: false`.

### 6.7 Known residual channels

CI mode reduces disclosure; it does not make a failure report secret-free.

- **Step count.** The printed count is chosen by the shrinker (within §6.4), so
  it carries up to about 10 bits per failure at the default limit
  (log2 of 1001), and more with a larger `maxShrinkSteps`.
- **Iteration number.** It depends on the seed and on which case failed first.
- **Failure ID.** A panic and a counterexample are told apart.

### 6.8 Raw thrown text outside CI mode

With `isCi: false`, `verdict.message` carries the thrown value's text and the
counterexample **unescaped**, including newlines, `#` and control characters.
The library does not sanitise it. A consumer that writes it into TAP, or any
other line-oriented or markup format, must sanitise it first.
