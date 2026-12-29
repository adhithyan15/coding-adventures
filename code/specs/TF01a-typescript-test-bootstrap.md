# TF01a — TypeScript Bootstrap Harness (L0) & Zero-Dependency Test Runner

**Status:** Implementation in progress. Spec-first delivery under TF00, TF01, and VER00 §7.1.

**Layer:** Repository-wide test framework and zero-dependency tooling.

**Builds on:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [VER00 — Verified Shipping Program](VER00-verified-shipping-program.md) (§2.1, §5, §7.1, §10 Phase 0)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation and Boundary

Over 90% of repository security vulnerabilities and Dependabot alerts originate from third-party JavaScript/TypeScript testing dependencies (`vitest`, `@vitest/coverage-v8`, and their transitive tree of over 90 packages per package).

This specification establishes the official **TypeScript lane** of the Level 0 bootstrap harness (`test-bootstrap`), providing:
1. **Zero External Runtime Dependencies:** The package relies purely on the ECMAScript standard library and Node.js built-ins (`node:test`, `node:assert`, `node:fs`, `node:path`, `node:process`). `package.json` contains an empty `"dependencies": {}`.
2. **Canonical TF01 Conformance:** Directly executes and validates the full `test-bootstrap-v1` self-corpus (all 1,256 cases in `cases.json` and `cases.tfv`).
3. **Pure Deep Equality:** Bit-exact IEEE-754 float comparison (preserving `-0 !== +0` and canonicalizing NaN payloads), arbitrary-precision integers up to 1000 digits via native `BigInt`, byte sequences (`Uint8Array`), strings, lists, and maps.
4. **Deterministic Run Protocol:** Seeded pseudo-random execution with SplitMix64, FNV-1a 64 test-id hashing, Fisher-Yates array shuffling, isolated per-test sub-seeds, panic/exception containment, and TAP version 14 output.
5. **Ergonomic Level 1 Matchers:** Drop-in assertions (`describe`, `it`, `test`, `expect`, `beforeEach`, `afterEach`, `beforeAll`, `afterAll`) allowing pure TypeScript packages to drop `vitest` and `jest` completely.
6. **Built-in Coverage Gating:** Native coverage measurement using Node 22's `--experimental-test-coverage`.

---

## 2. Package Architecture

Package root: `code/packages/typescript/test-bootstrap`
Package name: `@coding-adventures/test-bootstrap`

```
code/packages/typescript/test-bootstrap/
  ├── package.json               # Zero runtime dependencies; devDeps: typescript only
  ├── tsconfig.json              # Strict ES2022 module configuration
  ├── BUILD                      # Standard build & test script
  ├── BUILD_windows              # Windows build & test script
  ├── CHANGELOG.md
  ├── README.md
  ├── required_capabilities.json # Audited capabilities (fs:read, proc:exit)
  ├── src/
  │   ├── types.ts               # Core AST, token, and verdict types
  │   ├── tfv.ts                 # TFV v1 zero-dependency parser & validator
  │   ├── verdict.ts             # Closed verdict vocabulary (Pass, Fail, failure IDs)
  │   ├── deep_equal.ts          # Pure deep equality matching TF01 §3.1
  │   ├── prng.ts                # SplitMix64, FNV-1a 64, bounded draw
  │   ├── harness.ts             # L0 runner, shuffling, isolation, TAP v14 reporter
  │   ├── matchers.ts            # expect() assertions built on deep_equal
  │   ├── runner.ts              # node:test bridge (the command is test-bootstrap-cli, TF01b)
  │   └── index.ts               # Public exports
  └── tests/
      ├── conformance.test.ts    # 1,256 TF01 self-corpus test cases
      ├── sabotage.test.ts       # Mandatory negative failure detection
      └── matchers.test.ts       # Level 1 matcher unit tests
```

---

## 3. TFV v1 Parser Implementation Rules

The parser reads `cases.tfv` and enforces all TF01 §2 invariants:
1. **Header:** Exactly `tfv 1\n`.
2. **Comment/Blank Lines:** `#` comments and empty lines are skipped.
3. **Record Structure:** `<id> R<n> K<field> <value> ...`
4. **Value Prefixes:**
   - `N`: `null`
   - `T`: `true`, `F`: `false`
   - `I<int>`: Decimal integer up to 1000 digits (parsed as `BigInt`). Rejects leading zeros, `I-0`, non-digit characters.
   - `D<16 hex>`: 64-bit IEEE 754 float bit pattern (parsed using `DataView` and `BigInt`). Must be exactly 16 lowercase hex characters.
   - `X<hex>`: Byte string (`Uint8Array`). Must be lowercase hex of even length.
   - `S<hex>`: UTF-8 string encoded as lowercase hex.
   - `L<n>`: List of `n` values.
   - `M<n>`: Map of `n` key-value pairs.
5. **Nesting Depth Guard:** Maximum depth is 64. Depth 65 triggers immediate rejection.
6. **Strict Syntax:** Rejects duplicate fields, duplicate map keys, uppercase hex, trailing tokens, or multiple consecutive spaces.

---

## 4. Deep Equality Specification

`deepEqual(actual: Value, expected: Value): Verdict`

- **null / boolean:** Strict value identity.
- **integer (`BigInt`):** Mathematical integer equality.
- **float (`Float64`):**
  - If both are NaN: Equal (all NaN payloads compare equal).
  - If `-0` and `+0`: Not equal (`Object.is(-0, +0)` is false).
  - Otherwise: Exact numeric bit equality.
- **bytes (`Uint8Array`):** Same length and identical byte values at each index. Never equals text.
- **text (`string`):** Exact Unicode scalar sequence equality. Never equals bytes.
- **list (`Value[]`):** Same length and pairwise `deepEqual`.
- **map (`Map<Value, Value>`):** Same size, and for every key-value pair, there exists a deep-equal key with a deep-equal value.
- **different kinds:** Always returns `Fail("not-deep-equal")`.

---

## 5. Matchers API (Level 1)

`expect(actual)` provides:
- `.toBe(expected)`: Reference / primitive identity (`Object.is`).
- `.toEqual(expected)`: Pure deep equality via `deepEqual`.
- `.toStrictEqual(expected)`: Structural deep equality including prototype / property checks.
- `.toBeTruthy()`, `.toBeFalsy()`: Truthiness checks.
- `.toBeNull()`, `.toBeUndefined()`, `.toBeDefined()`: Null/undefined predicates.
- `.toBeGreaterThan(n)`, `.toBeGreaterThanOrEqual(n)`: Numeric order.
- `.toBeLessThan(n)`, `.toBeLessThanOrEqual(n)`: Numeric order.
- `.toBeCloseTo(n, precision = 2)`: Floating-point delta comparison.
- `.toContain(item)`: Substring or array inclusion.
- `.toHaveLength(len)`: Array/string length check.
- `.toThrow(expectedError?)`: Exception catching and message/error check.
- `.not`: Inverted matchers for all of the above.

---

## 6. Sabotage Mode & Failure Proof

Per TF01 §1.3 and §6:
Every harness must prove it detects failures. Running with `--sabotage` intentionally inverts one or more assertion outcomes or injects deliberate errors, verifying that:
1. The harness reports failure in TAP v14 (`not ok ...`).
2. The exit code is strictly non-zero (1).
3. The failure ID matches the closed failure vocabulary.

### 6.1 `never-pass` for real test files

The corpus sabotage above says nothing about a package's own test files. For
those, the preload
`node --import @coding-adventures/test-bootstrap/never-pass --test ...` makes
every assertion helper of this package fail (KILN22 §4.2, decision P19). The
library reads no environment variable: the preload injects the mode, which can
be set only once and not after the first test definition or assertion. This
replaces the `TF_SABOTAGE` variable KILN22 §4.2 names. `test-bootstrap-cli` (TF01b) adds the preload
for `--sabotage never-pass` with test files and rejects every other mode there
(exit 2). `Suite.run` writes TAP only to an
injected `HostTapOut` and other diagnostics only to a `HostReport`
(`src/host-ports.ts`); with neither, the report is in `Summary.tapOutput`. Ids
and messages are escaped as `host-tap-out` (VER38) fixes, so none can forge a
TAP line. A failing property reports only a
digest, with no input and no thrown text, unless its caller passes
`revealCounterexamples: true`; no `CI` variable is read. Assertions in this package's hooks and in `describe` bodies keep their real
verdict.

Each test defined with this package's `it`/`test` reports whether its own body
reached an assertion. Assertions made by subtests or subtest hooks do not count.
A test declared or marked `todo` or `skip` is never reported as asserted. A
judge requires for every test name: `not ok`, no `TODO`/`SKIP`/cancellation, and
an `asserted` line. A missing line is a failure. A `t.todo()` or `t.skip()`
written after an assertion never runs under sabotage (the assertion throws
first), so the judge must also reject `TODO` and `SKIP` in the normal run.

**Marker grammar.** The marker is a node:test diagnostic:

```text
marker  = "tf-never-pass: " kind " " name
kind    = "asserted" | "no-assertion"
name    = JSON string of the full test name ("suite > test"), with U+2028 and
          U+2029 also written as \u2028 and \u2029
wire    = indent "# " tap-escape(marker)
```

`tap-escape` is node's TAP reporter escaping: every `\` is written `\\` and every
`#` is written `\#` (this includes the backslashes of the JSON escapes). A reader
strips the indent and `# `, replaces `\\` with `\` and `\#` with `#` in one
left-to-right pass, then parses the name as JSON. Test output on stdout also
appears as `#` lines, so the marker is evidence against mistakes, not against a
test that forges it. The package README lists the other limits.

---

### 6.2 Planned: `--dom` for React tests

Not implemented. `--dom` adds a preload, `test-bootstrap/dom`, that installs
the globals of the repo-owned `dom-env` once, before any test module loads,
and test-bootstrap gains `createExpect(matchers)`. test-bootstrap takes no
dependency on `dom-env`: the preload imports the sibling package by a fixed
relative URL, and only if the package under test declares it as `file:`. See
[BR05 §7](BR05-react-testing-dom.md#7-the-runner-option-test-bootstrap---dom)
and [CI-S16 R7](CI-S16-no-monkey-patching.md#the-runner-realm-exception).

---

## 7. Migration Pilot: `code/packages/typescript/bitset`

As the first proof of Vitest retirement:
1. `code/packages/typescript/bitset` replaces `vitest` with `@coding-adventures/test-bootstrap`.
2. `package.json` eliminates `vitest` and `@vitest/coverage-v8` devDependencies.
3. `BUILD` and `BUILD_windows` use Node 22 native test runner:
   ```sh
   node --test --experimental-test-coverage
   ```
4. All existing tests pass with zero third-party packages installed.

---

## 8. Level 1 Parity Surface (Vitest/Jest exit)

Goal (owner directive): drop `vitest`, then `jest`, completely. Level 1 grows
only by what the remaining test suites measurably use. Two policies bound the
growth; both follow CLAUDE.md rules 16-19 (host services behind narrow injected
interfaces):

* **No module mocking** (`vi.mock`, `jest.mock`, `vi.hoisted`, `vi.resetModules`,
  import interception) and **no global stubbing** (`vi.stubGlobal`, `vi.stubEnv`).
  Code under test takes a narrow interface (filesystem, DOM wrapper, env, fetch,
  randomness) as a constructor/factory parameter; the test passes a fake of that
  interface. The real adapter is wired only at the application boundary.
* **No fake timers** (`useFakeTimers`, `advanceTimersByTime`, `runAllTimers`,
  `setSystemTime`; no patching of `setTimeout`/`Date`). Code that needs time takes
  an injected clock/scheduler interface (candidate: the D21a time capability,
  spec PR #21778). Components are tested in isolation; when composed, tests use
  spies to assert that components call each other in the right order.

### 8.1 Survey (origin/main, 2026-12-17)

Scope: every test file (`tests/`, `test/`, `__tests__/`, `*.test|spec.ts(x)`) of
the 119 packages whose `package.json` still declares `vitest` (118) or `jest`
(1: `gradient-descent`): 1,104 test files, 119 packages. Counts are "files /
packages". Provided = already present before this change or added in section 8.2.

| API | files / pkgs | Provided |
|---|---|---|
| `toBe` 897/115, `toEqual` 781/88, `toContain` 485/68, `toHaveLength` 418/56, `toBeGreaterThan(OrEqual)` 275+127, `toBeLessThan(OrEqual)` 126+144, `toBeNull` 141/39, `toBeDefined` 148/31, `toBeUndefined` 110/22, `toBeTruthy` 34/11, `toBeInstanceOf` 29/18, `toBeCloseTo` 25/14, `toBeNaN` 6/3, `toStrictEqual` 3/1, `.not` 382/77 | | existing |
| `toThrow` 233/80 (regex 932 uses, string 132, Error class ~308, none 292), `toThrowError` 3/3 | | existing; `toThrowError` + Error-instance + asymmetric arg added |
| `toMatch` | 331/24 | added |
| `toMatchObject` | 206/26 | added |
| `toHaveBeenCalled` 21/13, `CalledTimes` 22/12, `CalledWith` 25/12, `CalledOnce` 7/7, `LastCalledWith` 2/2 | | added (+ `NthCalledWith`) |
| `toHaveProperty` | 32/3 | added |
| `toContainEqual` 5/5, `toBeTypeOf` 5/5 | | added |
| `.rejects` 45/18, `.resolves` 29/16 | | added |
| `expect.arrayContaining` 34/8, `objectContaining` 8/7, `any` 7/6, `stringContaining` 2/1, `stringMatching` 2/2, `anything` 1/1, `expect.fail` 1/1 | | added |
| `it.each`/`test.each` 68/23 (array rows; 2 files use template-literal tables), `describe.each` | | added (array, object, template rows) |
| `it.skipIf` 9/4, `it.runIf` 5/4, `describe.skipIf/runIf` 5/4 | | added (reported as skipped, never as passed) |
| test timeout argument / option | 15/9 | added (`it(name, fn, ms)`, `it(name, {timeout}, fn)`) |
| `beforeAll` 37/10, `afterAll` 9/7, `beforeEach` 49/18, `afterEach` 80/23 | | existing |
| `it.skip/only/todo`, `toMatchSnapshot`, `toSatisfy`, `toBeOneOf`, `expect.assertions/hasAssertions/extend/soft/poll` | 0 | not needed; `skip/only/todo` are node's |
| `vi.fn` 44/21, `vi.spyOn` 28/8 | | added (`fn`, `spyOn`, `vi.fn/spyOn`) |
| `mockImplementation(Once)` 26/9, `mockReturnValue(Once)` 2/2, `mockResolved/RejectedValue(Once)` 4/4, `mockClear/Reset/Restore` 14/9, `.mock.calls/results/lastCall` 11/7 | | added |
| `vi.restoreAllMocks` 17/7, `clearAllMocks` 2/2, `vi.mocked` 3/3, `isMockFunction` | | added |
| `vi.useFakeTimers` 5/4, `advanceTimersByTime*`, `runOnlyPendingTimersAsync`, `useRealTimers` 5/4, `setSystemTime` 1/1 | | **not provided** (clock interface) |
| `vi.mock`/`jest.mock` 2/2, `vi.hoisted` 1/1, `vi.resetModules` 1/1 | | **not provided** (dependency inversion) |
| `vi.stubGlobal` 6/3, `vi.stubEnv` 1/1 | | **not provided** (inject the capability) |
| `vi.waitFor` / `vi.setConfig` | 1/1, 1/1 | not provided (use awaited promises) |
| jest-dom matchers (`toBeInTheDocument` 17/8, `toHaveAttribute` 8/4, `toHaveTextContent` 6/6, `toHaveClass`, `toHaveValue`, `toHaveFocus`, `toBeDisabled`, `toBeEmptyDOMElement`) and `@testing-library`/`jsdom` imports | 55/21 | **not provided**: the DOM interface and simulated DOM are BR04's `DomPort` and its fakes; separate waves (BR04 E5-E8) |
| tests importing `node:fs`/`node:os`/`node:child_process` directly | 281/27 | not a runner feature: filesystem capability fakes (rule 17) |

Only `gradient-descent` uses Jest. It needs `describe/it/expect`, `toBe`,
`toBeCloseTo`, `toEqual`, `toBeLessThan` and nothing in the "not provided" rows.

**Packages that need a dependency-inversion refactor** (cannot migrate by an
import swap):

| Package | Uses | Interface to extract |
|---|---|---|
| `forme-deploy-runner-fs-adapter` | `vi.mock("node:fs/promises")` + `vi.hoisted` | a narrow `FileSystem` port (read/write/rename/rm of the exact paths used) injected into the adapter factory |
| `human-language-data` | `vi.mock("node:child_process")` + fake timers (`modality-owner-read`) | `ProcessSpawner { spawn(cmd, args): ChildHandle }` port and `Scheduler` (20 s timeout) injected into `readAnchoredModalityTrack` |
| `forme-authoring-preview` | fake timers (~38 uses in `preview.test.ts`) | `Scheduler { setTimeout(fn, ms): Handle; clear(h) }` |
| `ui-components` (`CalendarView`, `useAnimatedNumber`) | fake timers, `setSystemTime` | `Clock { now() }` and `FrameScheduler`; DOM through a wrapper |
| `logic-gates-visualizer` | fake timers (`SequentialLogic`) | `Scheduler` |
| `todo-app` | fake timers, `setSystemTime`, `stubGlobal("crypto"/"localStorage")` | `Clock`, `IdGenerator { randomUUID() }`, `KeyValueStorage` |
| `unix-history-simulator` | `vi.resetModules` | factory for the browser entry (no module-level singleton) |
| `forme-cli` | `stubGlobal`, `stubEnv` (`deploy.test.ts`) | `Fetch` port and `Environment` port |
| `ml-learning-visualizer` | `stubGlobal("navigator")` | `Navigator`-shaped capability wrapper |
| `visicalc` | `stubGlobal` of `requestAnimationFrame`, `matchMedia`, `ResizeObserver`, file pickers, `navigator`, `isSecureContext` | DOM/host wrapper (`FrameScheduler`, `MediaQuery`, `FilePicker`, ...) |

### 8.2 Provided Level 1 surface

Matchers: everything in section 5, plus `toMatch`, `toMatchObject` (recursive
subset; arrays must have equal length), `toContainEqual`, `toHaveProperty(path[,
value])` (`"a.b[0].c"` or an array path), `toBeTypeOf`, `toThrowError` (alias),
`toThrow(Error instance | asymmetric matcher)`, `.resolves`/`.rejects` (for
`.rejects`, the rejection reason is the thrown value, so
`rejects.toThrow("msg")` works), and the mock matchers `toHaveBeenCalled`,
`CalledTimes`, `CalledOnce`, `CalledWith`, `LastCalledWith`, `NthCalledWith`
(1-based) and `toHaveBeenCalledBefore`. Asymmetric matchers: `expect.any`,
`anything`, `objectContaining`, `arrayContaining`, `stringContaining`,
`stringMatching`; they work inside `toEqual`, `toHaveBeenCalledWith` and
`toHaveProperty`. `expect.fail(msg)`.

Test definition (`describe`, `it`, `test`): `.each` (array rows spread as
arguments, scalar rows as one argument, object rows, tagged-template tables;
titles use `%s %d %i %f %j %o %O %p %# %%` or `$key.path`), `.skipIf`, `.runIf`
(skipped tests appear as `# SKIP` in TAP; they are never reported as passes,
see issue #21696 for the L0 `Skip` verdict), `.skip/.only/.todo` from `node:test`,
and a Vitest-style timeout argument.

Call recording: `fn()` and `spyOn(obj, method)` with `mockImplementation(Once)`,
`mockReturnValue(Once)`, `mockResolvedValue(Once)`, `mockRejectedValue(Once)`,
`mockClear/Reset/Restore`, `.mock.calls/results/contexts/lastCall`, and
`.mock.invocationCallOrder`: a process-wide strictly increasing sequence number
per call, so spies on different objects can be ordered. `expectCallOrder(a, b,
c)` and `toHaveBeenCalledBefore` compare the *first* call of each spy.
`mockReset` returns to the original implementation (Vitest >= 3 semantics);
`restoreAllMocks` restores `spyOn` spies only. `spyOn` refuses non-configurable
properties with a message pointing at dependency injection.

`vi` is a namespace exposing only `fn, spyOn, isMockFunction, mocked,
clearAllMocks, resetAllMocks, restoreAllMocks`, so a migration can be an import
change for suites that only record calls, and fails to compile (a deliberate
signal, pinned by `@ts-expect-error` fixtures) for suites that need
`vi.mock`/timers/stubs.

### 8.3 Set / Map equality

Vitest's `toEqual` treats `Set` and `Map` as unordered. Level 1 now does too:
`Map` entries already matched in any order; a `Set` is encoded by `toValue` as a
one-entry map keyed by a reserved sentinel (`"\0set"`) whose value is a map of
members, so Set equality is order-insensitive with multiplicity, and a Set never
equals an array, Map or plain object. 53 `toEqual(new Set(...))` call sites in 23
files rely on this. The TF01 conformance corpus is unaffected: it compares
`Value`s directly (`valuesEqual`) and never calls `toValue`; the corpus stays
green. L0 `deep_equal` on a `list` is still order-sensitive.

Known remaining Level 1 differences from Vitest `toEqual` (unchanged here, not
relied on by the survey): `undefined` and `null` are equal; `Date`, `RegExp` and
`Error` objects compare as empty maps; class identity is ignored; without a
matcher, a `Map` with string keys equals the object with the same entries;
`toContain` uses deep equality.

### 8.4 Comparisons that can be trusted in both directions (#22704)

A comparison has three answers: equal, different, and **cannot tell**. The third
throws, so that neither a matcher nor its `.not` passes on it.

| thrown                  | when |
|-------------------------|------|
| `UncomparableError`     | `toStrictEqual` meets two distinct values of one prototype whose state no key shows (`Headers`, `Promise`, `WeakMap`, a class with `#private` fields), and nothing visible tells the whole values apart |
| `ComparisonLimitError`  | a limit below is reached, or the call stack runs out |

- **Visible differences win.** A readable built-in with private state that
  already differs in its readable part is different, not uncomparable. A `Set`
  or `Map` that can be paired without comparing the hidden values (the identical
  member is present) is equal.
- **Pairing is complete.** `Set` members and `Map` entries are paired by a greedy
  starting assignment followed by augmenting paths over all actual members, so a
  pairing is found whenever one exists, whatever the matchers accept. Matcher
  search also looks into an error's `name`, `message`, `cause` and `errors`.
- **A tag is not a brand.** An object whose `Symbol.toStringTag` was chosen by
  its owner, a user class or a bare prototype object is not treated as the
  built-in it names. Arrays are recognised by `Array.isArray`.
- **A plain object is not a collection.** Where a comparison walks values (a
  matcher is involved), an expected `{}` matches no `Set`, `Map` or bytes.

Limits, per assertion. Comparisons made inside a matcher draw on the same budget
and depth as the assertion that holds the matcher:

| limit | value |
|-------|-------|
| units of work | 10,000,000: one per pair of values or pairing step, one per 16 typed-array elements compared, one per 16 elements whose keys are listed |
| levels of nesting | 400; a `Set` or `Map` level counts as two, because it takes more stack. A cold comparison just under the cap must fit in half of V8's default stack (it was 1,000 until a value just under that cap overflowed the stack on macOS arm64) |
| matchers that are direct members of one `Set` or `Map` | 1,000 |

Cycles end because a pair already being compared is assumed equal; a failed
trial pairing takes back the assumptions it made. The same record shows each pair
of a shared or cyclic graph only once. Large typed arrays that must be tried
against many partners can reach the budget; that is a clean failure, never a
pass.

### 8.5 A `describe` body that throws (#22723)

`node:test` reports a suite whose body throws as `not ok`, but counts no failed
test, and exits 0 when no test had been registered yet. This package's
`describe` (every variant, including `.each`) catches a throw or a rejection
from the body and registers a failing test, `describe body threw`, in that
suite. The run then reports `fail` above zero and exits non-zero, with or without
`never-pass`, and a judge sees a test with no `asserted` marker. A `skip` suite's
body does not run, and a failure inside a `todo` suite does not fail the run.
This covers only `describe` imported from this package, not `node:test`'s.

## 9. Coverage gate (KILN22 P11)

`tests/coverage_gate.mjs` judges the lcov report file by file, lines and branches
at 95% or more. Missing or self-contradicting evidence fails: an empty report, an
absent file, a count that is not a whole number, more hits than found (`LH`/`LF`,
`BRH`/`BRF`, `FNH`/`FNF`), a summary key repeated within one record, anything but
a new record after `end_of_record`, and a file reported twice under any spelling
of its path. `BUILD` and `BUILD_windows` both run it.
