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

### Stricter than today

| # | Current behaviour | Where (`src/`) | Contract |
|---|---|---|---|
| S1 | No limit on nodes, edges, name, label or property size, and **no output size limit on DOT or Mermaid** (`dot_over_budget` fails). The ASCII table alone has `maxOutputBytes` (default 16 MiB, hard maximum 256 MiB) | whole package | section 4 limits, chosen at construction |
| S2 | Any string is a name or label, empty and control characters included; a lone surrogate is accepted. Renderers escape controls, and `toDot` refuses `initial` on a graph with a node `""` (the start marker's id) | `addNode`; labeled `addEdge` | `INVALID_NAME`, `INVALID_LABEL` |
| S3 | An infinite weight is accepted | `graph.ts` | `INVALID_WEIGHT` |
| S4 | Errors interpolate names and the whole cycle path, and carry them as fields (CWE-209) | `graph.ts` | bare codes; `find_cycle` returns the path as data |
| S5 | Self-loop and weight failures are plain `Error` | `graph.ts` | `SELF_LOOP`, `INVALID_WEIGHT` |
| S6 | `add_edge` silently overrides a `weight` entry in its properties | `graph.ts` | `INVALID_PROPERTY` |
| S7 | Property values are not checked at run time (any object, `NaN`, `Infinity`) | `graph.ts` | closed `PropertyValue` |
| S8 | `nodes`, `edges`, `successors`, `predecessors` follow insertion order; closure, dependents and `affectedNodes` follow search order | `graph.ts` | canonical bytewise order |
| S9 | `topologicalSort` is first-in-first-out from insertion order, so its result depends on how the graph was built. The Go package already returns the smallest order | `graph.ts` | smallest order |
| S10 | Sorting is by UTF-16 code unit (attribute order no longer reads the locale) | `graph.ts`; `visualization.ts` | bytewise (code point) order |
| S11 | There is no way to ask for a cycle except by catching the sort's error | `graph.ts` | `find_cycle` |
| S12 | Labeled `removeEdge` reports `NodeNotFoundError`; plain `removeEdge` reports `EdgeNotFoundError` for the same case | `labeled-graph.ts` | `EDGE_NOT_FOUND` for both |
| S13 | `nodeAttrs` for an unknown node is ignored. Attribute keys are now a closed set, and `initial` must name a node in both DOT and Mermaid | `visualization.ts` | `NODE_NOT_FOUND` |
| S14 | DOT and Mermaid output now follows section 7 for the contract's rendering examples, except the one under S1 | `visualization.ts` | section 7 |
| S15 | Column widths count UTF-16 units | `visualization.ts` | code points |

## Running the examples against TypeScript

A throwaway Node adapter ran the 85 examples that need an implementation. The other 13 use only
models and were evaluated by the checker (13 true, 0 false).

| Group | Pass | Fail |
|---|---:|---:|
| nodes and edges | 15 | 0 |
| names, weights, self-loops, limits | 4 | 12 |
| reserved names | 2 | 3 |
| properties | 4 | 1 |
| order, cycles, reachability | 11 | 8 |
| labeled graphs | 8 | 2 |
| rendering | 2 | 13 |
| **total** | **46** | **39** |

This run predates the fixes above. Every failure corresponded to a row above. The 15 rendering
examples were run again after the fixes: 14 pass, and the one that does not is
`dot_over_budget` (S1). The adapter is not checked in, so **this is not
evidence for any rung**. There is also no strict reference implementation yet, so the expected
values of the failing examples have not been confirmed by running code.

## VER gap analysis (VER00 §3)

No `evidence.bindings`, adapter or generated suite exists, so every rung is `not-live`.

| Rung | What exists today | Gap |
|---|---|---|
| E0 audit | `required_capabilities.json` declares none; `src/` imports only its own files | no analyzer run, no locked-box observation, no weakness-registry report |
| E1 unit | unit and regression tests in `directed-graph-test-cli`; each source file gated at 95% line and branch | examples not bound |
| E2 integration | none needed beyond the package (no capabilities) | the language has no `scenario` blocks |
| E3 property | none | 20 claims to bind; needs a generator of **reachable** graphs, in shuffled insertion order |
| E4 fuzz | none | targets for names, labels, renderer escaping, operation sequences |
| E5 proof | none | no TypeScript proof tooling ([#22588](https://github.com/adhithyan15/coding-adventures/issues/22588)) |
| E5 bounds | 45 `bound` blocks, declarations only | no step counter or harness; B2 and B11, which broke `depth` and `steps`, are fixed but not measured by a harness |
| Microbenchmarks | none | no `budget` blocks (the language has none here); proposed: sort, groups and `affected_nodes` on chain, fan and dense graphs of 10^3 to 10^5 nodes |

**Coverage.** Before the hardening slice (Node 22, measured on the TypeScript sources, tests from
`directed-graph-test-cli`): `graph.ts` 97.67% lines and 94.24% branches, `visualization.ts` 100%
and 93.64%, total 98.85% and 95.33%. After it, all four files are at 100% of both, and the test
program fails if any one file drops below 95% (P11).

## CWE matrix

Status words follow VER15a, as in KILN22 §10.5: **excluded** (cannot happen, mechanically
checked), **discharged** (all required evidence supplied), **open** (anything else). Nothing is
excluded or discharged today, because no analyzer or binding has run. "Planted" names the negative
control the pilot should add.

| Class | (a) By construction | (b) Proved | (c) To test, and the planted bug | (d) Residual | Status today |
|---|---|---|---|---|---|
| CWE-74 / 94 DOT and Mermaid injection | closed attribute keys; synthetic Mermaid ids | none | parse the output and compare the node and edge set; fuzz names and labels. Plant: drop one escape | a renderer's own HTML handling; Mermaid must run with `securityLevel: strict` | open: defects fixed (B4, B5); no parse-back or fuzz evidence |
| CWE-79 / 116 output encoding | as above | none | as above | the consumer embedding the text in HTML must still encode it | open: see CWE-74 row |
| CWE-674 recursion | required: none | none | chain of `max_nodes`. Plant: recursive search | mutual recursion is not detected by the analyzer | open: fixed (B2), tested at 10^5 nodes |
| CWE-400 / 770 exhaustion | limits admitted before storing | none | each limit at, and one past; refused input allocates nothing | a caller may raise a limit to the hard maximum | **open, broken** (S1); B8 fixed |
| CWE-407 complexity | binary-searchable or indexed adjacency | none | step counter on adversarial shapes. Plant: per-node search | counter is blind to uncounted work | open: fixed (B11, B12); no step counter |
| CWE-835 infinite loop | every node enqueued once | none | cyclic inputs on every algorithm | engine defects | open |
| CWE-1321 prototype pollution | `Map` only, or `Object.create(null)` with own keys | none | reserved names and keys round-trip. Plant: a plain-object bag | analyzer rule not live | open: fixed (B10), tested |
| CWE-20 input validation | none | none | rejection corpus per operation | meaning of a well-formed name is the caller's | open (S2, S3, S7) |
| CWE-209 error leaks input | bare codes | none | no message holds input text. Plant: interpolate a name | stack traces show file paths | **open, broken** (S4) |
| CWE-843 type confusion | TypeScript types vanish at run time | none | non-string names, object values | as above | open |
| CWE-190 integer overflow | numbers do not wrap; counts stay far below 2^53 | none | output-size arithmetic for the table (nodes × labels) | none known | open |
| CWE-697 incorrect comparison / order | bytewise order, no locale | none | astral and BMP names; shuffled insertion | none known | open (S9, S10) |
| CWE-208 timing | no secret by contract | none | not tested | names and shape affect time | excluded once `no_secret_inputs` is analyzed |
| CWE-22, 78, 89, 362, 367, 502 | no file, process, database, thread or deserialiser | capability audit | analyzer; plant `eval` and a `node:fs` import | static analysis is bypassable | open until the analyzer runs |
| CWE-415, 416, 476, 125, 787 | garbage-collected, no FFI | none | analyzer | engine defects | open until the analyzer runs |

## Not expressible in Warrant today

See section 9 of the `.warrant`. The largest gap: models cannot loop, so reachability, ordering,
cycle finding and escaping have **no reference model**. They rest on examples and on claims.

## Checking the file

The checker is `coding_adventures_warrant_grammar`. It parses and type-checks this document
(342 declarations) and evaluates the 13 model-only examples. The repository tests that scan
`code/specs/contracts/` arrive with the lz77 contract (PR #22598); until that merges, no CI job
reads this file.

## V2 entry validation

[The staged v2 interface](../../fixtures/directed-graph-v2-interface/directed-graph-v2.warrant) defines the pilot ports,
factory and explicit error rows. Use the v1 contract as the behavioral
baseline when porting examples, claims and refusal witnesses.
The fixture ports all 108 examples in the canonical v1 contract after
[#24408](https://github.com/adhithyan15/coding-adventures/pull/24408). The 13
pure model examples run without an implementation. The other 95 call graph
operations. Nine success expectations use `Ok` because v2 adds a declared
argument error to those operations. Run the generated operation examples, properties, fault controls
and declared error rows against the selected implementation before release.

The `profile interface` migration adds the fieldless
`GraphError.INVALID_ARGUMENT = 15` (DG-015). It preserves the names and ordinals
of DG-001 through DG-014 and the TypeScript signatures for valid calls.

[Generated port entry validators](../../VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#44-ports-factories-and-entry-validators)
throw DG-015 when a runtime argument fails its declared type or shape. Each v2
operation with caller arguments includes DG-015 in its error row. Validate
arguments before calling the implementation or changing graph state. Pass
checked snapshots of records, variants and lists to the implementation, and
follow each port's ownership promises for byte views.

The existing domain errors and their precedence apply after entry validation.
For example, an incorrectly sized view supplied to a `Bytes<8>` weight
parameter fails entry validation. An eight-byte value encoding a nonfinite
weight reaches graph validation and reports `INVALID_WEIGHT`. DG-015 carries
no argument text, path, count or other payload.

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
| Q10 | Should the port grouping and the value-passing form move to `profile interface` when it lands (VER37 §3)? | plain `v1` | Use the v2 interface with DG-001 through DG-014 preserved and fieldless DG-015 for malformed runtime arguments. |

Consumers that a fix must rebuild and check: `cli-builder` (uses `hasCycle`,
`transitiveClosure`), `state-machine` (`LabeledDirectedGraph`, `transitiveClosure`),
`diagram-layout-graph` (`topologicalSort`, `CycleError`), `tree`, `markov-chain`. About a
hundred packages list this one in `package.json`, mostly transitively.
