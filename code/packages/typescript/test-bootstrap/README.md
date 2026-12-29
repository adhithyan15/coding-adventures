# @coding-adventures/test-bootstrap

Zero-dependency TypeScript/JavaScript Level 0 bootstrap harness, TFV v1 parser, and Level 1 unit test matchers (TF01 / TF01a).

## Principles

1. **Zero External Runtime Dependencies:** Relies purely on Node.js built-ins (`node:test`, `node:assert`, standard library). No `vitest`, no `jest`, no transitive dependency tree.
2. **Canonical TF01 Conformance:** Pinned against the `test-bootstrap-v1` cross-language self-corpus (1,256 cases).
3. **Pure Deep Equality:** Spec-compliant float bit pattern comparisons, arbitrary-precision integers up to 1000 digits, byte arrays, strings, lists, and maps.
4. **Deterministic Run Protocol:** Seeded SplitMix64 pseudo-random ordering with isolated sub-seeds and TAP version 14 output.
5. **Drop-in Matchers:** Familiar `describe`, `it`, and `expect` assertions to retire third-party test runners cleanly.
6. **Declarative CLI Runner:** Built with internal `@coding-adventures/cli-builder` supporting `--seed`, `--sabotage`, `--reporter`, `--filter`, and `--bail`.

## Sabotage: proving a suite can fail (`never-pass`)

A suite that passes proves little until it has been seen to fail. Run it with
the `never-pass` preload and every assertion fails: each `expect` matcher
(negated or not, `.resolves`/`.rejects` too), `expect.fail`,
`expectCallOrder`, `assertProperty`, `Ctx.deepEqual` and `Ctx.errorIs`.

```sh
node --experimental-strip-types --import @coding-adventures/test-bootstrap/never-pass \
     --test --test-reporter=tap tests/*.test.ts
```

**The run must fail, but a non-zero exit is not enough.** One real assertion
anywhere makes the exit non-zero. A judge must require, for **every test name**,
all of: `not ok`, no `# TODO` or `# SKIP`, and the asserted diagnostic. A broken
hook also makes an empty test `not ok`, so only the diagnostic shows that the
test's own body asserted something:

```text
# tf-never-pass: asserted "lz77 > round trip"
# tf-never-pass: no-assertion "lz77 > empty input"
```

The exact grammar is in TF01a §6.1. Assertions made in subtests (`t.test`) or
subtest hooks do not count for the parent body.

Rules:

- The mode is injected, not read from the environment. The preload runs before
  any test module (in the runner and in each test file's process) and the mode
  can be set only once, so a test cannot change it. The CLI's
  `--sabotage never-pass FILES` adds the preload for you. Any other `--sabotage`
  mode with test files is a usage error (exit 2); it used to be accepted and
  ignored.
- The preload and the tests must resolve to the same copy of this package. With
  two copies the run passes, which a judge rejects.
- Assertions in hooks and directly in `describe` bodies keep their real
  verdict. Otherwise one `expect` in a `beforeEach` would make every empty test
  in the suite look checked.
- Only tests defined with this package's `it`/`test` are reported by name, and
  only hooks from this package get the rule above.
- Assertions made by `node:assert`, or by another package's own helpers, are not
  affected, so tests using only those get no asserted diagnostic.
- The diagnostics catch mistakes, not a hostile test. A test can read the
  process arguments, print a look-alike line with `console.log`, or call
  `t.todo` through the prototype. A judge needs its own source rules for that.
  A `t.todo()`/`t.skip()` placed after an assertion never runs under sabotage, so
  a judge must reject `TODO` and `SKIP` in the normal run too.
- It detects tests that assert **nothing**, not tests that assert too little.

`--filter`, `--reporter` and `--bail` are still ignored when the CLI is given
test files.

## toEqual and toStrictEqual

`toEqual` compares data: a class instance equals a plain object with the same
fields, a `Buffer` equals its bytes, and `null` equals `undefined`.
`toStrictEqual` also compares prototypes, tells `null` from `undefined`, sees
array holes, compares only own enumerable keys (symbols included), and compares
`Date`, `RegExp`, `URL`, buffers, errors (and `DOMException`), maps and sets by
content.

It fails closed. Comparing keys decides only for plain objects, arrays,
`arguments` and instances of user classes. Every other built-in or host value
(iterators, `WeakMap`, `Promise`, `Headers`, `CryptoKey`, `KeyObject`, `Intl`
objects) keeps state no key shows, and so does an instance of a class that
declares `#private` fields. Such a value equals itself; compared with a
**different** value of the same prototype, the matcher throws
`UncomparableError`, so neither `toStrictEqual` nor `.not.toStrictEqual` passes.
Functions and symbols are simply different. A `Symbol.toStringTag` that the
value or a user class chose is not believed. An `Array` subclass does not equal
an `Array`. These are stricter than Vitest. One limit remains: state that a user
class keeps outside the object (a `WeakMap`, a closure) cannot be seen.

Both `toEqual` and `toStrictEqual` honour asymmetric matchers among the members
of a `Set` and the keys and values of a `Map`, and find a pairing whenever one
exists. Where a matcher is involved, an expected `{}` matches no `Set`, `Map` or
bytes. A custom matcher that compares values receives the running comparison as
the second argument of `asymmetricMatch`.

The cost is bounded (for `toEqual` and `toMatchObject`, when a matcher or a
subset match makes them walk the value). The assertion throws
`ComparisonLimitError`, with or without `.not`, past any of these, matchers
included:

- 10,000,000 units of work (a pair of values or a pairing step is one unit; so
  are 16 typed-array elements compared, or listed to find extra properties);
- 400 levels of nesting (`MAX_COMPARE_DEPTH`), where a `Set` or `Map` level
  counts as two. The cap is sized so that a cold comparison just under it uses
  less than half of V8's ~984 KB stack; a test checks that in a fresh process;
- 1,000 matchers as direct members of one `Set` or `Map` (`MAX_MATCHER_MEMBERS`);
- the call stack.

A large unordered `Set` of objects, or of large typed arrays, in very different
orders can reach the work limit.

## A `describe` body that throws

`node:test` alone counts no failed test for it, and exits 0 if no test had been
registered. This package's `describe` registers a failing test, `describe body
threw`, so the run fails. `node:test`'s own `describe` is not covered: read
fixtures at module top level there. A `--test-name-pattern` that filters out the
stand-in test filters out its failure too.

## Coverage gate

`BUILD` and `BUILD_windows` require 95% of lines and of branches in every `src/`
file on its own (`tests/coverage_gate.mjs`). An empty report, a missing file, a
coverage-ignore comment or a report that contradicts itself (more hits than
found, a repeated count, a count outside a record, one file under two spellings)
fails. `bin/cli.mjs` is not yet gated. `BUILD` also checks that the `files` list
in `tsconfig.json` matches `src/`.

## Host services

`src/` reads no environment and owns no output stream. The sabotage mode arrives
through the preload. `Suite.run` takes two ports (`src/host-ports.ts`):

- `tap`, a `HostTapOut`: typed TAP records. `tapText(writeLine)` turns them into
  lines, escaping every id and message so that none can forge a line. Without
  it the report is only in `Summary.tapOutput`.
- `report`, a `HostReport`: diagnostics that are not TAP (a panic's stack).

A failing property reports only a digest of its counterexample, and omits the
text of anything thrown, which may quote the input. To see them while debugging
on your own machine, pass `revealCounterexamples: true` to `checkProperty`,
`assertProperty` or `executeWarrantModule`. Do not turn it on where output is
public. No environment variable is read.
The two node modules the library needs stay in host files, and the core takes
them as arguments (KILN22 P28):

| host file              | imports            | core it serves                               |
|------------------------|--------------------|----------------------------------------------|
| `src/runner.host.ts`   | `node:test`        | `createRunner(host: TestHost)` in runner.ts  |
| `src/sabotage.host.ts` | `node:async_hooks` | `armSabotage(mode, host: AsyncHost)`         |

Only `index.ts` and the `./runner` subpath (both serve `runner.host`) and the
`./never-pass` preload wire them in, so existing imports work unchanged. A
self-test holds `src/` to this and bans host globals. These are hand-written
bridges, to be generated from Warrant capability contracts.

`bin/cli.mjs` wires stdout and stderr in. It still calls the host directly and
declares none of that authority; rebuilding it as a composition package is
separate work.

The self-corpus run accepts only `--sabotage always-pass`; other modes exit 2.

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

## `--dom`

```sh
test-bootstrap --dom dist-test/*.test.js
node --import @coding-adventures/test-bootstrap/dom --test dist-test/*.test.js
```

Each test file's process starts with a DOM from the sibling `dom-env` as its
globals, so React and Testing Library find one at import time. The working
directory's `package.json` must declare `@coding-adventures/dom-env` as a
`file:` dependency. The names are fixed and cannot be redefined: inject host
behaviour into the component instead. Call Testing Library's `cleanup` in an
`afterEach` of your own.

## Added matchers

`expect` is frozen. `createExpect` returns a new one with more matchers, and
refuses a name that is already taken:

```ts
import * as dom from "@testing-library/jest-dom/matchers";
const expect = createExpect(dom);
```
