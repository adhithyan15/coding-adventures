# @coding-adventures/directed-graph-test-kit

A **shattering test kit** for the directed-graph contract
([`directed-graph.warrant`](../../../specs/contracts/directed-graph/directed-graph.warrant)).
A consumer's test registered through it runs against the real
[`@coding-adventures/directed-graph`](../directed-graph), once per seeded *schedule*, and in each
schedule everything the contract leaves unspecified comes out different. A test that only relies
on what the contract promises passes every schedule. A test that leans on something else -- an
error's text, how it prints, its own keys, the step meter's exact counts -- fails in its own pull
request, with the seed and a replay line.

It is written by hand as the **template** for what a Warrant generator will later produce
([VER37](../../../specs/VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md)
§5.8, "the composer's shatter shim").

## How it fits VER37

| VER37 | Here |
|---|---|
| §3.3 silence means UNSPECIFIED | the contract README's "Promises and shattered dimensions" lists both sides |
| §5.3 the shattering table | `src/dimensions.ts`: error text, extra fields, display, the step meter |
| §5.4 seeds | `src/seeds.ts`: 8 mandatory seeds from the test name alone, then 3 from the suite seed (32 daily) |
| §5.7 doubles must pass conformance | `tests/conformance.test.ts`, `tests/self-check.test.ts`, `fixtures/negative/` |
| §5.8 the composer's shim | `src/graphs.ts`, `src/kit.ts`, `src/shim.ts` |

What is **promised**, and passed through untouched: every result and its canonical (code point)
order, the smallest topological order, which error wins, all-or-nothing refusals, determinism,
fresh results and copied input, the output budget, and each error's `code`, `codeName` and class
(`instanceof NodeNotFoundError` still holds).

What is **shattered**, differently in every schedule:

| Dimension | What the kit does |
|---|---|
| Error text | `message` and `stack` are random text (never promisable, VER37 §4.3) |
| Extra fields | one extra string-keyed and one symbol-keyed property, named from the seed |
| Display | `toString`, `toJSON`, `Symbol.toPrimitive` and `Symbol.for("nodejs.util.inspect.custom")` return random text |
| Step meter | per schedule: as reported, split into two calls, inflated by 1 to 3 units, or followed by an extra call; random schedules mix them per report |
| The graph's class | graphs are forwarding wrappers, so `instanceof Graph` is false |

The kit never refuses a call the package accepts, never reorders a result and never changes a
code: those are promises. As VER37 §5.8 says, a shim cannot vary what it has no model for --
which of several applicable errors is chosen, or values inside a result. Those need generated
doubles.

## Usage

```ts
import { it, expect } from "@coding-adventures/test-bootstrap";
import { NodeNotFoundError } from "@coding-adventures/directed-graph";
import { shimSuite } from "@coding-adventures/directed-graph-test-kit";

const shimTest = shimSuite({ seed: "my-package", test: it });

shimTest("plans the build", (kit) => {
  const g = kit.graph();                       // a real Graph, shimmed
  g.addEdge("compile", "link");
  g.addEdge("assemble", "link");
  expect(g.topologicalSort()).toEqual(["assemble", "compile", "link"]);   // promised order
  expect(() => g.removeNode("missing")).toThrow(NodeNotFoundError);       // promised class
  expect(kit.toDot(g)).toContain('"compile" -> "link"');
});
```

The body gets a `kit`:

| Member | What it is |
|---|---|
| `kit.graph(options?)` | a new `Graph`, shimmed; takes what `new Graph` takes |
| `kit.labeledGraph(options?)` | a new `LabeledDirectedGraph`, shimmed; `underlying()` is shimmed too |
| `kit.toDot`, `kit.toMermaid`, `kit.toAsciiTable` | the package's renderers, given the real graph behind a wrapper; refusals and the table's meter shattered |
| `kit.seed`, `kit.schedule` | this run's seed (16 hex digits) and schedule (`index`, `kind`, `seed`, `meter`) |

A consumer whose code builds graphs itself takes a factory parameter (CLAUDE.md rule 16) and is
handed `kit.graph` in its tests; see `cli-builder`'s `buildFlagGraph` and
`cli-builder-test-cli/tests/flag-graph.test.ts` for the worked example.

`shimSuite` options:

| Option | Meaning |
|---|---|
| `seed` | the suite seed: a VER37 `ver37.seed/1` artifact, or a fixed string or number. Chooses the random schedules only |
| `test` | the runner's registrar, such as test-bootstrap's `it` (injected: the kit imports no runner) |
| `randomSchedules` | random schedules after the 8 mandatory ones; default 3, VER37's daily run uses 32 |
| `replay` | run only the schedule with this index, as a failure's replay line says. Local use only |

A failure is a `ShimFailure` whose message names the test, the schedule, its seed and meter
mode, what was thrown (an uncaught contract error by its code, since its text is random), and a
one-line replay:

```
directed-graph-test-kit: "plans the build" failed under schedule 2 of 11 (mandatory, seed 0x…, meter inflated): AssertionError: …
  replay: shimSuite({ seed: <same seed>, test, replay: 2 }) runs schedule 2 alone
```

A failure that comes and goes with the seed is not "flaky": the test relies on something the
contract leaves open, and the test is what needs fixing.

## How it works

The graphs are real graphs held by **composition**. A frozen wrapper keeps the real graph in a
private field and forwards every public operation with its arguments exactly as given. On the way
out, a refusal is replaced by a fresh error of the same class and code -- the package's own error
object is never touched (CI-S16) -- and decorated with the schedule's random text, extra fields
and display hooks. Results are not copied or sorted: the wrapper must not hide a broken promise
by repairing it. A subclass of `Graph` would not do: the package's renderers read a graph through
the frozen prototype methods, so that an overriding subclass cannot lie to them, which means a
subclass's overrides would never be seen there (and directed-graph is moving to refuse subclass
instances outright). The kit's renderers look the real graph up again before calling the
package's.

Options reach the package through a Proxy stand-in that answers every question (own-ness, reads,
keys, prototype) from the caller's object at the moment the package asks, so the package still
reads each option once, ignores inherited ones, and turns a throwing getter into its own refusal.
Only a function-valued `meter` is replaced, by a shattering wrapper around it.

Nothing in `src/` touches a host API: no clock, timer, filesystem, environment or console. The
randomness is test-bootstrap's SplitMix64, seeded per schedule; the test runner is a parameter.

## Layout

| Path | What it is |
|---|---|
| `src/seeds.ts` | suite seeds, the schedule list of a test, seed text |
| `src/dimensions.ts` | how each unspecified dimension is shattered |
| `src/graphs.ts` | the forwarding wrappers; `GraphPort` and `LabeledGraphPort` |
| `src/kit.ts` | what a body is handed; the options stand-in |
| `src/shim.ts` | `shimSuite`, `ShimFailure` |
| `tests/conformance.test.ts` | under every schedule, property-generated operation sequences give the same results, codes, classes and state as the plain package |
| `tests/self-check.test.ts` | shatter coverage (§5.7): every unspecified dimension takes two or more values across schedules; the wrappers cover the whole public API |
| `tests/negative-controls.test.ts` | consumer tests relying on `message`, `String(error)`, `JSON.stringify(error)`, own keys, meter totals or call counts fail under the kit and pass against the plain package; one asserting only promises passes |
| `tests/dimensions.test.ts`, `tests/seeds.test.ts`, `tests/shim.test.ts` | the parts one at a time |
| `fixtures/negative/` | sabotaged kits, never exported: shattering off (must fail coverage), codes swapped (must fail conformance) |
| `hooks/` | the coverage gate, as in `directed-graph-test-cli` |

## Why the tests live in the package

`directed-graph` keeps its tests in a separate `directed-graph-test-cli` program because the
planned test runner depends on `cli-builder`, which depends on `directed-graph`: the runner must
not test its own dependency. The kit is not in that chain -- nothing the runner needs imports it
-- and its tests run on plain `node --test` with test-bootstrap. VER37 §5.1 places a kit's
self-check in the kit itself (`tests/self-check.test.ts`, `fixtures/negative/`), so they are
here. The same gate applies: each source file at 95% of lines and branches, a missing file
counted as a failure, and `node:coverage` directives refused.

## Running

The `BUILD` file installs the dependency chain leaf-to-root, checks the source list, builds,
type-checks the tests and runs them:

```bash
npm test   # after the installs in BUILD
```

## Limits and gaps

- **No contracts package yet.** VER37 R2 says a test kit depends only on contracts and test
  support. There is no `directed-graph-contracts`, so this kit wraps the implementation
  package directly; it moves onto the contracts package when Warrant generates one.
- **No seed artifact step.** VER37 §5.4's `ver37-seed` build step, which digests a package's
  inputs into `.ver37/seed.json`, does not exist yet. Suites pass a fixed seed; the 8 mandatory
  schedules, which do not depend on it, are the ones that matter most.
- **What a shim cannot shatter** (VER37 §5.8): error choice among several applicable codes,
  values inside results, partial work. A generated fake could; this kit has no model.
- The run multiplier is 11 per test (VER37 slice T4 measures it); keep shimmed bodies small.
