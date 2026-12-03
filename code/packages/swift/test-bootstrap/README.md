# TestBootstrap (Swift)

The Swift lane of the **TF01 Level 0 bootstrap harness**
([TF01l](../../../specs/TF01l-swift-test-bootstrap.md)), Level 1 `expect(...)`
matchers, VER05 property-based testing engine
([VER05k](../../../specs/VER05k-swift-pbt-engine.md)), and VER06 fuzz engine
([VER06l](../../../specs/VER06l-swift-fuzz-engine.md)). Zero external
package dependencies: the library uses only the Swift standard library and
`Foundation`. It replays the shared `test-bootstrap-v1` (85 cases), `pbt-v1`
(25 cases), and `fuzz-v1` (25 cases + Go oracle vectors) corpora.

## Level 0 Bootstrap Harness & Level 1 Matchers (TF01l)

```swift
import TestBootstrap

let suite = Suite()
suite.add("math/addition") { ctx in
    ctx.deepEqual(.fromInt(2 + 2), .fromInt(4))
}

let exitCode = runMain(suite) // TAP v14 on stdout (# tf-lane: swift, upfront 1..N)

try expect(["b": 2, "a": 1]).toEqual(["a": 1, "b": 2])
try expect(-0.0).not.toBe(0.0)
try expect(Double.nan).toBe(Double.nan)
```

* **TFV v1 AST, strict parser & encoder (`Tfv`):** `TfvValue`, `TfvRecord`,
  `Tfv.parseFile`, `Tfv.encodeValue` / `encodeRecord` / `encodeFile`, `Tfv.toValue`,
  and IEEE-754 big-endian bit operations via `Double.bitPattern` /
  `Double(bitPattern:)` (`doubleToF64Bits`, `f64BitsToDouble`, `canonicalF64`,
  `f64Equals`, `valuesEqual`).
* **Closed 15-ID failure vocabulary (`BootstrapFailureIds`, `isRegisteredFailureId`):**
  Enforced at the TAP serialization boundary (`Bail out! invalid failure id` on
  unregistered IDs).
* **Deterministic run protocol (`Harness`):** UTF-8 byte-order sorting,
  `SplitMix64` Fisher-Yates `shuffleOrder`, isolated per-test `subSeed`, upfront
  flushed `1..N` plan, `do/catch` thrown-error containment without leaking error
  messages, YAML double-quoted escaping, `--seed`, `--sabotage always-pass`, and
  exit code `2` on CLI usage errors.
* **Standalone self-corpus CLI (`self-corpus-runner`):**
  `swift run self-corpus-runner` replays all 85 cases in
  `code/specs/fixtures/test-bootstrap-v1/cases.tfv` and supports
  `--sabotage always-pass` (verified externally by `code/scripts/warrant_negctl.py`).

## Property-Based Testing (VER05k)

A property test draws many random inputs, and when one breaks the property it
**shrinks** the input to the smallest one that still breaks it, so the failure
report says what is wrong instead of showing a 4,000-element accident.

## Usage

```swift
import TestBootstrap

// 1. Describe the inputs.
let gen = try Gens.int(0, 10_000)

// 2. State the property: true means "holds". Throwing is a property-panic.
let verdict = try Runner.check(
    seed: 42, gen: gen,
    options: Options(numTests: 100, maxShrinkSteps: 1000, ci: .off)
) { x in x < 100 }

verdict.passed        // false
verdict.failureId     // "property-counterexample"
verdict.minimal       // 100  (the smallest failing input)
verdict.shrinkSteps   // how many accepted shrink moves it took
```

Generators compose: `Gens.list`, `bytes`, `tuple2`, `tuple3`, `map`, `filter`,
`andThen` (flat-map; it is deliberately not called `bind`), `oneOf`, `frequency`.
Integers wider than 64 bits use the package's capped `BigInt` (`Gens.i128()`,
`Gens.integer(min, max)`).

## The honest runner

* zero cases is `property-exhausted`, never a pass;
* a thrown error is `property-panic`; a generator error is `property-exhausted`;
* the reported minimal witness is **re-verified**; a lying shrinker cannot change
  the verdict;
* with `ci: .on` or the default `.unset` the verdict carries no seed, witness or
  minimal, only a `repro-fnv` correlation id. Use `ci: .off` locally.

**Swift cannot catch traps.** A property that indexes out of range, overflows,
force-unwraps `nil` or calls `fatalError` crashes the test process. Return
`false` or `throw` instead.

## Resource limits

Shrinking runs inside a hierarchical budget (VER05e section 4.1): every public
entry opens a child scope, every property evaluation is charged up to the
outermost root, all or nothing. The scope lives in a thread-local and a
`TaskLocal`: `Task {}`, `async let` and task groups inherit it, but a bare
`Thread` or `DispatchQueue` block gets a fresh, unconnected root. To keep such
work inside the budget capture the scope and re-enter it:

```swift
let scope = Runner.currentScope()
Thread.detachNewThread { scope?.run { _ = try? Runner.check(/* ... */) } }
```

Checks and shrinks nested more than 64 deep on one thread are refused.

## Fuzzing (VER06l)

A coverage-guided mutational fuzz engine lives beside the property engine and replays the
shared `fuzz-v1` corpus exactly ([VER06l](../../../specs/VER06l-swift-fuzz-engine.md)).

```swift
let report = try FuzzEngine.run(
    corpus: [Array("seed".utf8)],
    options: FuzzOptions(maxIterations: 5000, seed: 7)
) { data, h in
    try h.scope("parse") {            // a frame label, for crash grouping
        h.edge(Handle.edgeId("start"))
        try h.tick()                  // one unit of work; throws after the step budget
        if data.first == 0x41 { h.edge(Handle.edgeId("A")) }
        if data.starts(with: [0x41, 0x42]) { throw ParseError.bad }   // a crash
    }
}
report.isClean            // false when anything crashed, timed out or ran out of memory
report.coverageTier       // "caller-reported", or "black-box-uninstrumented" if no edge was reported
FuzzSignature.tapFailures(report, target: "parse", firstTest: 1)
// ["not ok 1 - parse [fuzz-crash:ab12cd34]"]   (opaque: no input, no seed, no message)
```

* **Coverage is caller-reported** (`h.edge`). Compiler sanitizer coverage is future work
  (spec section 4.2).
* **A thrown error is a crash.** Its kind is the error's type name; its message is never read.
  Swift traps (index out of range, overflow, force-unwrap, `fatalError`) and stack overflows kill
  the process and cannot be caught: run such targets in a separate process and feed the outcome
  to `FuzzEngine.runOutcomes`.
* **Budgets are cooperative.** `h.tick()` and `h.reserve(n)` throw once the budget is spent and
  keep throwing; a target that swallows the error is still a timeout or OOM. A loop that never
  ticks cannot be stopped, so CI needs an external wall-clock limit.
* **A handle is per execution.** It is retired when the target returns: a `Thread` or `Task` the
  target left running can no longer touch coverage or budgets, but it keeps running, so join your
  own threads.
* The report and options never print the seed or any input. Minimal inputs and the corpus are
  reachable only through `CrashRecord.minimalInput()` and `FuzzReport.corpus()`.

## Stack

```text
Harness (Suite / Ctx / runMain) ── Matchers (expect) ── SelfCorpus / self-corpus-runner
        │
Tfv (AST, parseFile, encode, valuesEqual) ── SplitMix64 (fnv1a64, shuffleOrder, subSeed)

Corpus / Runner ── Gens ── Shrink ── ShrinkBudget      FuzzEngine ── Mutate / Bitmap / Handle
        │            │                                  │
   StrictJson / Tfv  SplitMix64, BigInt            FuzzCorpus, FuzzSignature
```

## Tests

`swift test --enable-code-coverage`. The conformance suites replay the committed fixtures
`code/specs/fixtures/test-bootstrap-v1/cases.tfv` (85 cases),
`code/specs/fixtures/pbt-v1/cases.json` and `code/specs/fixtures/fuzz-v1/cases.json` (25 cases each;
the fuzz suite also checks Go's 820 oracle vectors) and carry their own
negative controls: per-case corruption must fail and name exactly that case,
dropped or truncated corpora fail, and sabotage hooks (`--sabotage always-pass`
via `warrant_negctl.py`) are caught.
