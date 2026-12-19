# @coding-adventures/test-bootstrap

Zero-dependency TypeScript/JavaScript Level 0 bootstrap harness, TFV v1 parser, and Level 1 unit test matchers (TF01 / TF01a).

## Principles

1. **Zero External Runtime Dependencies:** Relies purely on Node.js built-ins (`node:test`, `node:assert`, standard library). No `vitest`, no `jest`, no transitive dependency tree.
2. **Canonical TF01 Conformance:** Pinned against the `test-bootstrap-v1` cross-language self-corpus (1,256 cases).
3. **Pure Deep Equality:** Spec-compliant float bit pattern comparisons, arbitrary-precision integers up to 1000 digits, byte arrays, strings, lists, and maps.
4. **Deterministic Run Protocol:** Seeded SplitMix64 pseudo-random ordering with isolated sub-seeds and TAP version 14 output.
5. **Drop-in Matchers:** Familiar `describe`, `it`, and `expect` assertions to retire third-party test runners cleanly.
6. **Declarative CLI Runner:** Built with internal `@coding-adventures/cli-builder` supporting `--seed`, `--sabotage`, `--reporter`, `--filter`, and `--bail`.

## Frozen public objects (CI-S16 R5)

`Expectation` (constructor and prototype), `expect`, the asymmetric matcher
objects and classes, `vi`, `AssertionError`, `Ctx`, `Suite` and `LBool` are
frozen with `Object.freeze`. In strict mode (every ES module) a write such as
`Expectation.prototype.rejects = ...`, `expect.foo = 1`, `vi.fn = ...`,
`Object.defineProperty(Expectation.prototype, ...)` or
`Object.setPrototypeOf(Expectation.prototype, ...)` throws `TypeError` at the
patch site. Patching a shared test library makes every consumer depend on its
internals, and breaks them all when an internal such as a method changing into
a getter moves.

Do not patch these objects. If you need a matcher that is missing, add it to
test-bootstrap, or write a standalone helper function (or a local wrapper such
as `ExtendedExpectation` that calls `expect(...)` and delegates). The mocks
returned by `fn()` and `spyOn()` are per-call objects and are not frozen.

## Testing without module mocks or fake timers

test-bootstrap provides `fn()` / `spyOn()` call recording, parameterised tests
(`it.each`), `skipIf`/`runIf`, asymmetric matchers, `.resolves`/`.rejects` and
the usual Vitest/Jest matchers. It deliberately does **not** provide module
mocking (`vi.mock`/`jest.mock`), global stubbing (`stubGlobal`, `stubEnv`) or
fake timers (`useFakeTimers`, `advanceTimersByTime`, `setSystemTime`). Those
exist to reach around a hidden dependency; here the dependency is inverted
instead (CLAUDE.md rules 16-19):

1. The code under test depends on a narrow interface, passed in through a factory
   or constructor. It never imports `node:fs`, `document` or `Date` directly.
2. Tests pass a fake implementation of that interface. Each component is tested
   in isolation.
3. When components are composed, tests use spies to check that they call each
   other in the right order.
4. The real adapter is created only at the application boundary.

```ts
import { describe, it, expect, fn, expectCallOrder } from "@coding-adventures/test-bootstrap";

// The narrow interfaces the consumer actually needs.
interface Clock { now(): number }
interface Store { save(key: string, value: string): void }

// Factory: collaborators are parameters, nothing is imported from the host.
function createRecorder(clock: Clock, store: Store) {
  return { record: (k: string) => store.save(k, String(clock.now())) };
}

describe("recorder", () => {
  it("stamps with the injected clock (no fake timers)", () => {
    const clock: Clock = { now: () => 1234 };            // deterministic fake
    const store = { save: fn<Store["save"]>() };          // recording fake
    createRecorder(clock, store).record("a");
    expect(store.save).toHaveBeenCalledWith("a", "1234");
  });

  it("calls components in order", () => {
    const now = fn(() => 1);
    const save = fn<Store["save"]>();
    createRecorder({ now }, { save }).record("a");
    expectCallOrder(now, save);                           // or expect(now).toHaveBeenCalledBefore(save)
  });
});
```

`vi` is exported as a namespace with only `fn`, `spyOn`, `isMockFunction`,
`mocked`, `clearAllMocks`, `resetAllMocks` and `restoreAllMocks`, so a suite that
only records calls migrates by changing its import; a suite that calls
`vi.mock` or `vi.useFakeTimers` fails to compile and needs the refactor above.
`spyOn` is for an object you were handed (an injected collaborator), not for
module namespaces. Every call gets a process-wide increasing number in
`mock.invocationCallOrder`, which is what `expectCallOrder` compares. Set and
Map equality in `toEqual` is order-insensitive. See TF01a section 8.

## Fuzz campaign accounting

`fuzzTarget` validates its bounded options and copies the initial corpus before
calling the target. Its report keeps the legacy `iterations` field for mutation
calls and adds separate triage and mutation ledgers for `pass`, `crash`,
`timeout`, and `oom`. Callback exceptions still propagate. A clean report
requires a nonempty caller corpus, at least one mutation result, and only pass
outcomes; the compatibility fallback seed and a zero-iteration run are not
clean campaigns. These are returned-callback counts and caller-recorded edges,
not a process watchdog, enforced OOM/timeout, native coverage, or source-proof
claim. See `code/specs/VER06b-typescript-fuzz-engine.md` §8 for limits and
truncation behavior.
