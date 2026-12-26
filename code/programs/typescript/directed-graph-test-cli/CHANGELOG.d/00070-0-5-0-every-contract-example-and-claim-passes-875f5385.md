## 0.5.0 - every contract example and claim passes

- `tests/contract-examples.test.ts` reads the `.warrant` file and evaluates
  every one of its 98 `example` blocks against the package, through a small
  parser for the example language and an adapter table from contract
  operations to package calls. It asserts the example count, and its runner
  has negative controls. (It reads the contract at test time; the generated
  test kit will replace it.)
- `tests/contract-rules.test.ts` walks every branch of the rules the contract
  added -- limits, names and labels, property checks and byte accounting,
  error codes, canonical order, the labeled graph, render option order --
  and checks that each refusal leaves the graph unchanged.
- `tests/property.test.ts` now checks all twenty claims, adding
  `control_bytes_are_never_admitted` (against an independently written
  character rule), `cycle_exactly_when_one_is_found`, node and edge counts
  within their limits, and `dot_output_is_within_budget`.
- `tests/fuzz.test.ts` counts as a crash any error that is not a
  `DirectedGraphError` with a contract code; mirrors an operation into the
  safe twin only after the hostile graph accepted it; and now feeds hostile
  text into the DOT graph name and attribute values, where control
  characters are still allowed. Hand mutation check: removing the DOT
  renderer's line-feed escaping makes it fail.
- The old tests now pin the contract's behaviour: bare errors with codes,
  `findCycle()` instead of `CycleError.cycle`, names that are refused, and
  explicit `limits` for graphs above 65,536 nodes.
- The CWE-407 tests count work with the graph's injected `meter` (and the
  table's) instead of replacing `Array.prototype.shift`,
  `String.prototype[Symbol.iterator]` or a private map's `get` (CI-S16), with
  a negative control showing the counter catches quadratic work.
- The coverage guard measures `errors.ts` and `text.ts` too; every source
  file is at 95% lines and branches or more.
- `tests/fault-injection.test.ts` plants faults in every input of every entry
  point -- wrong types, getters that throw, values that flip after the first
  read, Proxies whose traps throw, endless and throwing iterables, a sparse
  array of length 2^32 - 1, a Map subclass that lies, a fake graph -- and
  checks that each call returns or throws a contract error, leaves the graph
  unchanged when it throws, and reads each value once. Against the package
  before the fix, 13 of its 21 checks failed and the sparse array crashed the
  process; all pass now.
- `tests/complexity-guard.test.ts` checks the work without the package's
  help. The step-meter tests count only what the package reports, and a
  review showed a quadratic traversal (`queue.shift()`, `seen.includes`) and
  per-cell text measuring both passing them. A source guard now bans
  whole-array scans in every source file and text measuring outside the
  table's memoised `size()`, each with a negative control. A timing check
  shows refusing a 20,000-label pair costs under half of rendering it.
- The 13 contract examples that called only a `model` now also ask the
  package the same question (`PROBES`) and fail if the two disagree;
  `admit_edge` builds a graph that realises the example's counts. Input
  graphs are built outside the `try`, so a graph that cannot be built fails
  the example instead of passing as the operation's `Err`. Reordering
  `addEdge`'s checks, or an off-by-one edge limit, now fails examples.
- Error checks look at hidden fields too: `Reflect.ownKeys` is exactly
  code, codeName, message, name and stack; there is no `cause`; and
  `util.inspect` with `showHidden` shows no caller text.
- `tests/red-team.test.ts`: 19 regression tests, one or more per break an
  independent red team and a second review demonstrated (forged errors, a
  meter that mutates the graph, overridden renderer inputs and tampered
  internal maps, ambiguous tables and labels, 4,000+ unescaped invisible
  code points, polluted options, text helpers on non-strings). All 19 fail
  against the package before the fix.
- `tests/cwe-matrix.json` and `tests/cwe-matrix.test.ts`: the CWE list is
  machine-checked. Each of 35 CWEs is either tested -- citing the exact
  titles of the tests that are its evidence, which must exist -- or excluded
  with a reason; the contract README's matrix must name the same CWEs. Two
  source guards, each with a negative control, are the evidence for the
  host-capability classes (only `./x.js` imports, no `eval`, `Function`,
  `require`, `process`, ...) and for CWE-1333 (every regex literal is a
  character class or fixed text).
- Review round 3 regressions in `tests/red-team.test.ts` (§10 and §3):
  blanks and leading marks escaped; unreachable internal state; subclass
  overrides never called; a stack-exhaustion sweep across both removals
  (every depth across the edge must leave the graph unchanged or finished);
  `isValidName` with hostile limits; inherited array elements. The three
  structural ones fail on the previous package.
- The stack-exhaustion test now covers every mutator (11 on Graph, 4 on the
  labeled graph), warms each up so the JIT has compiled it, sweeps 16 stack
  alignments, and measures the budget left so a drifted counter shows. It
  fails on the round-3 package.
