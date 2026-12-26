# The directed-graph contract (`directed-graph.warrant`)

[`directed-graph.warrant`](directed-graph.warrant) is the language-neutral contract for the
directed graph, the labeled graph and the three renderers
([DT01](../../DT01-directed-graph.md)). It states what the API **should** do. Where
[`typescript/directed-graph`](../../../packages/typescript/directed-graph/) differs, the
difference is listed below; nothing in the package changes with this document.

It is checked against TypeScript only (owner decision P10). The Go package, which the build tool
uses for `affected_nodes`, and the other ports are later runs of the same exercise.

## What it covers

45 operations, grouped by the port each belongs to. The Warrant language has no `port` construct
yet, so the grouping is this table and the comments in the file (VER37 W3706: at most 8
operations per port and 5 parameters per operation).

| Port | Operations |
|---|---|
| Construction (factory) | `new_graph`, `new_labeled_graph` |
| NodeStore | `add_node`, `remove_node`, `has_node`, `nodes` |
| EdgeStore | `add_edge`, `remove_edge`, `has_edge`, `edges`, `edge_weight`, `predecessors`, `successors` |
| GraphAndNodeProperties | `graph_properties`, `set_graph_property`, `remove_graph_property`, `node_properties`, `set_node_property`, `remove_node_property` |
| EdgeProperties | `edge_properties`, `set_edge_property`, `remove_edge_property` |
| GraphAlgorithms | `has_cycle`, `find_cycle`, `topological_sort`, `independent_groups`, `transitive_closure`, `transitive_dependents`, `affected_nodes` |
| LabeledStore | `add_labeled_node`, `remove_labeled_node`, `add_labeled_edge`, `remove_labeled_edge` |
| LabeledQueries | `has_labeled_edge`, `edge_labels`, `labeled_edges`, `labeled_successors`, `labeled_predecessors`, `underlying` |
| GraphRenderer | `to_dot`, `to_mermaid`, `to_ascii_table` |
| LabeledRenderer | `labeled_to_dot`, `labeled_to_mermaid`, `labeled_to_ascii_table` |

A graph is written as a value (before and after), because the language has no stateful objects.
A mutable implementation binds by treating `Ok(h)` as "the object is now `h`" and `Err` as "it
raised and did not change".

Algorithms on a labeled graph go through `underlying`. TypeScript's `edgesWeighted`,
`successorsWeighted`, `size` and `toString` have no operation of their own: `edges` returns
weights, and the others follow from `nodes` and `edges`.

The contract needs no capability. The graph is pure computation (CLAUDE.md rules 16 to 19), and
`required_capabilities.json` stays empty.

## How an implementation binds

`directed-graph` is in the test runner's dependency closure, so by decision P27 it **never
depends on a `*-contracts` package**, not even for types: contract test kits run on
`test-bootstrap`. When interfaces are generated from this contract, the package keeps an
in-package mirror, checked against the `.warrant` file for drift.

- The adapter converts types only. It adds no validation the library lacks.
- It must not sort or de-duplicate a **query** result. Only the abstract state returned by a
  mutator may be put in canonical order.
- Ordering evidence needs graphs built in a shuffled insertion order. A literal graph in an
  example is canonical, so loading it in listed order hides insertion-order dependence.
- A thrown exception maps to exactly one `GraphError` case. An unknown exception is a failure.
- No exception message or field may carry a name, label, path or count (CWE-209).
- Values the `.warrant` cannot express (a `NaN` or negative limit, a non-string name from
  untyped JavaScript, a lone UTF-16 surrogate, a render option outside its set) are tested by the
  lane itself.

## Divergences in `typescript/directed-graph`

Read from `origin/main` at `dd583163548`. "Probe" means the behaviour was reproduced by running
the built package (Node 22.23.5).

### Defects (all fixed, issue #22602)

B1 to B12 were fixed in the hardening slice. Each has a regression test, which failed before the
fix, in `typescript/directed-graph-test-cli` (`tests/hardening.test.ts` and
`tests/hardening-render.test.ts`). The "found" column describes the code as it was.

| # | Found | Fixed by |
|---|---|---|
| B1 | `CycleError.cycle` repeated the closing node: A, B, C, A, A | each node once, then the first again |
| B2 | `hasCycle` and the cycle search recursed; long chains threw `RangeError` (CWE-674) | explicit stack |
| B3 | the `\0`-joined edge key collided (CWE-1289) | two-level maps. Control characters in names are still accepted (S2) |
| B4 | `toDot` escaped nothing (CWE-74) | section 7 quoting; closed attribute set; `rankdir` checked |
| B5 | `toMermaid` escaped nothing (CWE-74) | synthetic ids and entity-coded labels; `direction` checked |
| B6 | `toMermaid` omitted nodes with no edge | every node is declared |
| B7 | a newline or `\|` forged table rows and columns | `\`, `\|`, `,`, lone `-` and controls escaped |
| B8 | `toAsciiTable` threw `RangeError` at 200,000 nodes | no spread; size checked first; `OutputLimitExceededError` |
| B9 | the closures included a start node on a cycle | never included |
| B10 | a `__proto__` property key was lost (CWE-1321) | `Map` property bags |
| B11 | `affectedNodes` was quadratic (CWE-407) | one search from all changed nodes |
| B12 | traversal queues used `Array.shift()` | read by index |

### Stricter than before (all closed)

S1 to S15 were the places where the package was looser than the contract. All are closed: the
package was brought onto the contract (directed-graph `CHANGELOG.d` rank 00070), and every row
has tests in `typescript/directed-graph-test-cli` -- the contract's own example for it in
`tests/contract-examples.test.ts`, and its rule walked branch by branch in
`tests/contract-rules.test.ts`. The "was" column describes the code before that change.

| # | Was | Now |
|---|---|---|
| S1 | no limit on nodes, edges, names, labels, properties, or DOT and Mermaid output | section 4 limits, chosen at construction; every renderer has `maxOutputBytes` |
| S2 | any string was a name or label, empty, control characters and lone surrogates included | `INVALID_NAME`, `INVALID_LABEL`; no node can be named `""` |
| S3 | an infinite weight was accepted | `INVALID_WEIGHT` |
| S4 | errors interpolated names and the cycle path and carried them as fields (CWE-209) | bare codes with fixed messages; `findCycle` returns the path as data |
| S5 | self-loop and weight failures were plain `Error` | `SELF_LOOP`, `INVALID_WEIGHT`; every error is a `DirectedGraphError` |
| S6 | `addEdge` silently overrode a `weight` entry in its properties | `INVALID_PROPERTY` |
| S7 | property values were not checked at run time | closed `PropertyValue`, checked |
| S8 | lists followed insertion or search order | canonical code-point order |
| S9 | `topologicalSort` was first-in-first-out from insertion order | smallest order |
| S10 | sorting was by UTF-16 code unit | code point order |
| S11 | no way to ask for a cycle except by catching the sort's error | `findCycle` |
| S12 | labeled `removeEdge` reported `NodeNotFoundError` | `EDGE_NOT_FOUND` for both |
| S13 | `nodeAttrs` for an unknown node was ignored | `NODE_NOT_FOUND`, after the options are checked |
| S14 | DOT and Mermaid output differed from section 7 | section 7, `dot_over_budget` included |
| S15 | column widths counted UTF-16 units | code points |

Callers whose names can hold anything now give the graph index-based names: the DFA in
`state-machine` (state i is `s<i>`) and the requires graph in `cli-builder` (flag i is
`f<i>`). The NFA, the modal machine and `markov-chain` built graphs nothing read; those were
removed.

## Promises and shattered dimensions

VER37 §3.3: a dimension the contract promises is honoured exactly; a dimension it is silent
about is UNSPECIFIED, and a consumer must not depend on it. The hand-written test kit
[`typescript/directed-graph-test-kit`](../../../packages/typescript/directed-graph-test-kit/)
(VER37 §5.8, the composer's shim) wraps the real package, passes every promised dimension
through untouched, and varies every unspecified one per seed, so that a consumer relying on one
fails in its own tests.

**Promised (honoured exactly, never varied):**

| Dimension | Where it is promised |
|---|---|
| Canonical order of every list and set: code point order; the topological sort is the smallest order | section 2, section 6 |
| Which error wins when several apply | section 5, "Which error wins" |
| All-or-nothing: a refused call changes nothing | section 2 |
| Determinism: equal calls on equal graphs give equal results | section 2 ("no result depends on insertion order, a hash seed or a locale") |
| Results are fresh copies; the caller's input is copied at the call | section 2 (a graph is a value) |
| The output budget: output of at most `max_output_bytes`, refused only when over it | section 4, section 7 |
| An error's `code` (`DG-001` ..) and `codeName`, and its class (`instanceof`) | section 5 |

**Unspecified (shattered by the kit):**

| Dimension | What the kit varies, per seed |
|---|---|
| Error text | `message` and `stack` are random text. VER37 §4.3: error text is never promisable |
| Extra fields | every error gains one extra string-keyed and one symbol-keyed property, both named from the seed |
| Display | an error's `toString`, `toJSON`, `Symbol.toPrimitive` and `Symbol.for("nodejs.util.inspect.custom")` return random text |
| The step meter (`GraphOptions.meter`, `AsciiTableOptions.meter`) | the units reported: extra units, extra calls, and one report split into several calls |
| The class of a graph | the kit hands out a wrapper that forwards to a real graph; a consumer that needs `instanceof Graph` is relying on a concrete class, not on the contract's operations |

The kit never refuses a call the package would accept, never reorders a result and never changes
an error's code or class: those are promised. It cannot vary what it has no model for (VER37
§5.8): which of several applicable errors is chosen, or values the contract leaves open inside a
result. Those need the generated doubles.

## Running the examples against TypeScript

`tests/contract-examples.test.ts` in `typescript/directed-graph-test-cli` reads this
`.warrant` file, parses each `example` block with a small evaluator for the example language,
and runs it: the 85 that need an implementation through an adapter table from contract
operations to package calls, and the 13 that use only models directly. It asserts that it found
all 98, and its runner has negative controls (a false example must fail).

| Group | Pass | Fail |
|---|---:|---:|
| all 98 examples | 98 | 0 |

The twenty claims are checked on generated graphs in `tests/property.test.ts` (400 cases each,
fixed seed), with negative controls. The evaluator reads the contract at test time, as a test
fixture; the generated test kit (VER31d section 6, step 3) will replace it, once the generated
Warrant parser can read this file.

## VER gap analysis (VER00 §3)

No `evidence.bindings` or generated suite exists, so every rung is still `not-live` for the
release gate. Hand-written tests in `directed-graph-test-cli` now cover what the generated suite
will, and are listed here as such.

| Rung | What exists today | Gap |
|---|---|---|
| E0 audit | `required_capabilities.json` declares none; `src/` imports only its own files | no analyzer run, no locked-box observation, no weakness-registry report |
| E1 unit | unit and regression tests; every example run from the `.warrant` by `contract-examples.test.ts` (98 of 98); each source file gated at 95% line and branch | the examples are run by a hand-written evaluator, not bound through `evidence.bindings` |
| E2 integration | none needed beyond the package (no capabilities) | the language has no `scenario` blocks |
| E3 property | `property.test.ts`: all 20 claims on 400 reachable graphs each (built by public operations), with negative controls; `sat-order.test.ts` checks the order claims against a SAT encoding | generated, not bound |
| E4 fuzz | `fuzz.test.ts`: operation sequences over hostile names, renderer output against a safe twin graph; hostile text in the DOT graph name and attributes | coverage-guided only by the test-bootstrap bitmap; not bound |
| E5 proof | none | no TypeScript proof tooling ([#22588](https://github.com/adhithyan15/coding-adventures/issues/22588)) |
| E5 bounds | 45 `bound` blocks; an injected `meter` counts work, and `hardening.test.ts` checks every traversal stays within a small multiple of nodes + edges, with a negative control | the meter is not yet driven from the `bound` blocks themselves |
| Microbenchmarks | none | no `budget` blocks (the language has none here); proposed: sort, groups and `affected_nodes` on chain, fan and dense graphs of 10^3 to 10^5 nodes |

**Coverage.** Before the hardening slice (Node 22, measured on the TypeScript sources, tests from
`directed-graph-test-cli`): `graph.ts` 97.67% lines and 94.24% branches, `visualization.ts` 100%
and 93.64%, total 98.85% and 95.33%. After it, all four files were at 100% of both. Since the
contract change there are six files (`errors.ts` and `text.ts` added), each at 95% or more of
both, and the test program fails if any one file drops below 95% (P11).

## CWE matrix

Status words follow VER15a, as in KILN22 §10.5: **excluded** (cannot happen, mechanically
checked), **discharged** (all required evidence supplied), **open** (anything else). Nothing is
excluded or discharged today, because no analyzer or binding has run. "Planted" names the negative
control the pilot should add.

This table is machine-checked against the TypeScript test program: `tests/cwe-matrix.json` in
`code/programs/typescript/directed-graph-test-cli` names, for each CWE here, the exact tests that
are its evidence, and `tests/cwe-matrix.test.ts` fails if a cited test is renamed or deleted, or
if this table and that list stop naming the same CWEs. The evidence is "proven to the best of our
abilities" -- tests that fail on a planted defect, fuzzing, a SAT cross-check and independent
red-team rounds (`tests/red-team.test.ts`) -- not a formal proof.

| Class | (a) By construction | (b) Proved | (c) To test, and the planted bug | (d) Residual | Status today |
|---|---|---|---|---|---|
| CWE-74 / 94 DOT and Mermaid injection | closed attribute keys; synthetic Mermaid ids | none | parse the output and compare the node and edge set; fuzz names and labels. Plant: drop one escape | a renderer's own HTML handling; Mermaid must run with `securityLevel: strict` | open: defects fixed (B4, B5); fuzzed against a safe twin, with a mutation check; no parse-back |
| CWE-79 / 116 output encoding | as above | none | as above | the consumer embedding the text in HTML must still encode it | open: see CWE-74 row |
| CWE-674 recursion | required: none | none | chain of `max_nodes`. Plant: recursive search | mutual recursion is not detected by the analyzer | open: fixed (B2), tested at 10^5 nodes |
| CWE-400 / 770 exhaustion | limits admitted before storing | none | each limit at, and one past; refused input allocates nothing | a caller may raise a limit to the hard maximum | open: limits in place (S1 closed), each tested at and one past; B8 fixed |
| CWE-407 complexity | binary-searchable or indexed adjacency | none | step counter on adversarial shapes. Plant: per-node search | counter is blind to uncounted work | open: fixed (B11, B12); step counter in place, with a negative control |
| CWE-835 infinite loop | every node enqueued once; input copies bounded; meter told once, after | none | cyclic inputs on every algorithm; endless iterables; a meter that grows the graph | engine defects | open: tested, including the red team's endless-closure case |
| CWE-1321 prototype pollution | `Map` only, or `Object.create(null)` with own keys | none | reserved names and keys round-trip. Plant: a plain-object bag | analyzer rule not live | open: fixed (B10), tested |
| CWE-20 input validation | none | none | rejection corpus per operation | meaning of a well-formed name is the caller's | open: S2, S3 and S7 closed, each with a rejection test |
| CWE-209 error leaks input | bare codes | none | no message holds input text. Plant: interpolate a name | stack traces show file paths | open: S4 closed; tests check no error holds input text |
| CWE-843 type confusion | TypeScript types vanish at run time; graphs branded; text helpers check types | none | non-string names, object values, fake strings, look-alike graphs | a `this` that is not a graph throws `TypeError`, as built-ins do | open: tested with a fault kit at every entry point |
| CWE-190 integer overflow | numbers do not wrap; counts stay far below 2^53 | none | output-size arithmetic for the table (nodes × labels) | none known | open |
| CWE-697 incorrect comparison / order | bytewise order, no locale | none | astral and BMP names; shuffled insertion | none known | open: S9 and S10 closed; shuffled-insertion and astral tests |
| CWE-208 timing | no secret by contract | none | not tested | names and shape affect time | excluded once `no_secret_inputs` is analyzed |
| CWE-22, 78, 89, 502 | no file, process, database or deserialiser | capability audit | a source guard: only `./x.js` imports, no `eval`, `Function`, `require`, `process`, ... Plant: `eval` and a `node:fs` import | a source guard is bypassable by obfuscation | open: guard in place with its negative control; analyzer not run |
| CWE-362 / 367 races and TOCTOU | single-threaded; caller input read once into a copy, checks run on the copy | none | values that flip after the check; a meter that mutates the graph mid-run | none known | open: tested (fault injection, red team) |
| CWE-117 / 150 / 451 / 1007 output that misleads | every Cc, Cf, Zl, Zp, Cs, default-ignorable and bidi code point escaped; table cells and labels escaped so two graphs never draw alike | none | every such code point, exhaustively; ambiguous-table and one-label-as-two cases. Plant: drop one escape | a viewer's homoglyphs (Latin "a" vs Cyrillic "а") are not escaped | open: tested exhaustively over the code points |
| CWE-248 / 755 exceptions | every caller throw becomes the documented error; a throwing meter is ignored | none | throwing getters, traps, iterators and meters; forged error objects | `TypeError` for a wrong `this` | open: tested; forged-error cases from the red team |
| CWE-1289 unsafe equivalence | two-level maps; no joined keys | none | names holding the old separator | none known | open: fixed (B3), tested |
| CWE-1333 regular-expression DoS | only single character classes or fixed text | none | a source guard on every regex literal. Plant: `/^(a+)+$/` | regexes built at run time are not scanned (there are none) | open: guard in place with its negative control |
| CWE-415, 416, 125, 787 | garbage-collected, no FFI | none | analyzer | engine defects | open until the analyzer runs |
| CWE-476 null dereference | inputs type-checked before use | none | `null`, `undefined` at every input | none known | open: tested |

## Not expressible in Warrant today

See section 9 of the `.warrant`. The largest gap: models cannot loop, so reachability, ordering,
cycle finding and escaping have **no reference model**. They rest on examples and on claims.

## Checking the file

The checker is `coding_adventures_warrant_grammar`. It parses and type-checks this document
(342 declarations) and evaluates the 13 model-only examples. The repository tests that scan
`code/specs/contracts/` arrive with the lz77 contract (PR #22598); until that merges, no CI job
reads this file.

## Open questions

| # | Question | The contract says today | Recommendation |
|---|---|---|---|
| Q1 | Canonical order, or leave result order unpromised (VER37 §3.3)? | canonical bytewise | Keep canonical: build systems need reproducible plans, and a promised order cannot be depended on by accident |
| Q2 | Smallest topological order, or TypeScript's first-in-first-out? | smallest | Keep: it matches Go and ignores insertion order. Check `diagram-layout-graph`, whose layout follows the order |
| Q3 | Does `transitive_closure` include a start node that is on a cycle? | never | Keep: it is what the documentation says. Check `state-machine` reachability when fixing |
| Q4 | Are the default limits right? | section 4 | Keep, after measuring the repository's build graph and the largest state machine against them |
| Q5 | Refuse infinite weights? | yes | Keep; no user in the repository was found that needs them, but only `src/` imports were read |
| Q6 | Is the closed DOT attribute set enough? | eight keys | Keep; add a key when a caller needs it. Never `URL` or `href` |
| Q7 | Mermaid ids become `n0`, `n1`; readable ids are lost | synthetic ids | Keep: readable ids are not injective or safe for arbitrary names |
| Q8 | Are `__proto__`-style names legal? | yes, ordinary | Keep. VER37 W3705 governs interface member names, not data |
| Q9 | Should `affected_nodes` keep ignoring unknown names? | yes | Keep: the build tool passes removed packages |
| Q10 | Should the port grouping and the value-passing form move to `profile interface` when it lands (VER37 §3)? | plain `v1` | Yes; one mechanical rewrite, same error codes |

Consumers that a fix must rebuild and check: `cli-builder` (uses `hasCycle`,
`transitiveClosure`), `state-machine` (`LabeledDirectedGraph`, `transitiveClosure`),
`diagram-layout-graph` (`topologicalSort`, `CycleError`), `tree`, `markov-chain`. About a
hundred packages list this one in `package.json`, mostly transitively.
