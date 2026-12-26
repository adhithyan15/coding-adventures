## Unreleased - every Warrant example and claim passes

BREAKING. The package now does what
`code/specs/contracts/directed-graph/directed-graph.warrant` says: all 98
examples and all 20 claims pass. The contract README's differences S1 to S15
are closed.

### Added

- Limits on every graph (`new Graph({ limits })`, `LabeledDirectedGraph`
  likewise): nodes, edges, name and label bytes, properties per list, value
  bytes and total property bytes, each with a default and a hard maximum
  (`DEFAULT_LIMITS`, `HARD_LIMITS`, `resolveLimits`). Renderers take
  `maxOutputBytes` (default 16 MiB). (S1)
- `src/errors.ts`: `DirectedGraphError` and fourteen subclasses, one per
  contract code `DG-001` to `DG-014` (`GraphErrorCode`). (S5)
- `src/text.ts`: `isValidName`, `utf8Length`, `compareText` (code-point
  order).
- `findCycle()` on both graphs, returning `[v0, ..., v0]` found depth-first
  from the smallest node, or `null`. (S11)
- `edgeCount` and `limits` getters; `graphPropertyList`, `nodePropertyList`,
  `edgePropertyList` as sorted pairs; properties may be given as pairs, so a
  `__proto__` key is plain data.
- `meter` option: an injected work counter, so tests check the contract's
  step bounds (CWE-407) without timing anything or patching built-ins.
- `LabeledDirectedGraph.underlying()` (a copy) and `edgeCount` (triples).

### Changed

- Names and labels must be 1..max bytes of UTF-8 without control characters
  (U+0000-001F, U+007F-009F), U+2028, U+2029 or a lone surrogate; anything
  else is `InvalidNameError` / `InvalidLabelError`. An empty label is refused.
  (S2)
- Every refused call changes nothing (all-or-nothing `addNode`, `addEdge`
  and property setters), checked in contract precedence order: names, then
  weight, then properties, then self-loop, then the limits. (S3)
- Errors carry only their code and a fixed message: `CycleError.cycle`,
  `NodeNotFoundError.node` and `EdgeNotFoundError.fromNode/.toNode` are gone
  (CWE-209); ask `findCycle()` for the cycle. A self-loop is `SelfLoopError`,
  a bad weight `InvalidWeightError`, instead of a plain `Error`. (S4, S5)
- A weight must be a finite number, also when set as the `weight` property;
  `addEdge` refuses a `weight` key among its properties. (S6)
- Every list and set is in canonical code-point order; `topologicalSort`
  takes the smallest ready node first, and `independentGroups` sorts each
  level. (S8, S9, S10)
- `LabeledDirectedGraph.removeEdge` of a missing node is `EdgeNotFoundError`,
  as for any missing edge. (S12)
- `affectedNodes` takes any iterable and refuses more names than `maxNodes`.
- Renderers check options first, then the nodes the options name, then the
  budget; `nodeAttrs` must be a `Map` of string values. `toDot` no longer
  needs to refuse a node named `""` -- no node can have that name.
- Width in the ASCII table counts code points, and the byte budget is exact
  for any UTF-8.
- `Graph` and `LabeledDirectedGraph` classes and prototypes are frozen, as
  are the error classes (CI-S16).

### Security

- Caller input is read once and bounded before it is walked
  (`src/input.ts`). Found by planting faults: a sparse array of length
  2^32 - 1 passed as properties crashed the whole process with a fatal
  out-of-memory error (it was spread into a new array); a getter that
  returned a valid value when checked and an object when stored got the
  object into the graph (CWE-367), and likewise for a DOT attribute value;
  `affectedNodes` read an endless iterable forever (CWE-835); and a getter,
  Proxy trap or iterator that threw escaped as a non-contract error. Each now
  becomes the contract error for that input, and the graph is unchanged.
- Renderers refuse an object that no graph constructor built (for example
  `Object.create(Graph.prototype)`), and read `nodeAttrs` through
  `Map.prototype.entries`, so a Map subclass cannot answer differently.
- A step `meter` that throws is ignored.
- Rendering a labeled pair no longer joins and escapes all of its labels
  before the budget is consulted. With a quarter of a million labels made of
  quotes, that one escape aborted the whole process, uncatchably, even at a
  1 KiB budget; Mermaid took 10.8 s to refuse. Labels are now escaped one at a
  time against the room left, and a piece whose raw size already exceeds it
  is refused unescaped (escaping never shrinks text). Refusing costs the
  canonical sort of the edges and little more.
- DOT's graph `name` and attribute values must be well-formed text of at most
  4096 bytes (`InvalidOptionError`): a 60-million-quote name also aborted the
  process, and a lone surrogate made the output 3 bytes longer per character
  than the budget had counted.
- The escape set now also covers U+00AD, U+034F, U+061C (the Arabic letter
  mark, a Bidi_Control), U+180E, U+2060..U+2064 and the tag characters
  U+E0000..U+E007F (written `\u{XXXXX}`). Variation selectors are kept.

### Red team

An independent red team, given only this package and its contract, and a
second security review of the fixes, demonstrated these; each is now a test
in `tests/red-team.test.ts`:

- A caller's getter, Proxy trap or iterator could throw an object built on
  `CycleError.prototype` -- or a real `new CycleError()` -- and it passed
  straight out with the caller's message, code and fields. Every throw from
  caller code now becomes the documented error; the package's own limit
  errors travel inside an unexported marker. `new DirectedGraphError(x)`
  takes only a real case.
- A step meter that changed the graph broke the algorithm it was counting
  (TypeErrors, removed nodes in results, and a five-node closure that ran
  until killed). The meter is now called once per algorithm, after it ends.
- Renderers called `nodes()`/`edges()` by ordinary dispatch, so an override
  on an instance or a subclass -- or a tampered internal map -- could inject
  DOT statements, draw undeclared nodes, emit `undefined --> undefined` or
  throw TypeErrors. Renderers now read one snapshot through the frozen
  prototype methods and validate every name, label and edge end.
- `utf8Length` counted a lone surrogate as 2 bytes; it is written as 3.
  It and `compareText` refuse non-strings (one never returned on a fake
  string of length Infinity).
- The ASCII table drew different graphs identically ("- " as the empty
  marker, "pay " as "pay", "-----" as the separator): leading `-` and edge
  spaces are escaped. One label "a, b" drew like two labels in DOT and
  Mermaid: `\` and `,` inside labels are escaped.
- The hand-written escape list missed 4,054 invisible code points; it is now
  built from Unicode properties (Cc, Cf, Zl, Zp, Cs,
  Default_Ignorable_Code_Point, Bidi_Control), variation selectors included.
- Options were read through the prototype chain (a polluted
  `Object.prototype` reconfigured every graph); only own properties count.
  A property bag must be an array or a plain object. `maxOutputBytes: null`
  is refused.
- The table's edge-space escape counts spaces with loops, not with
  `/ +$/`, which can backtrack quadratically; a source guard now keeps every
  regular expression in the package to a character class or fixed text.

A third review round found, and these are now fixed and tested:

- Blank characters other than the ASCII space (U+00A0, U+2003, U+3000,
  U+2800, ...), private-use and unassigned code points, U+FFFC, and a
  combining mark at the start of a name were written raw.
- Internal state was TypeScript-private only, and internal calls went
  through overridable methods: `Graph.prototype.edges` called
  `this.edgesWeighted()`, so a subclass drew edges not in the graph, and a
  subclass's `hasEdge` made `addEdge` throw the caller's error. State is now
  in `#private` fields; internal calls are non-virtual.
- Stack exhaustion during `LabeledDirectedGraph.removeEdge`/`removeNode`
  (and inside `Graph.removeEdge`) left the graph half-changed for good.
  Byte counts are taken before the first change, and the labeled graph
  restores its labels if the inner graph throws.
- `isValidName(text, max)` coerced a non-number `max` with the caller's code.
- A property list read inherited array elements (holes).

A fourth, verification review found the stack-exhaustion fix incomplete
once the JIT compiles the code: inlining removes the calls that proved
headroom, so the built-in `Map.delete` itself threw after the byte counter
had been lowered (each such error leaked property budget), and the labeled
graph's catch-and-restore needed `set`, heavier than the `delete` that had
passed. Now every mutation changes state first with the call that can throw,
follows it only with no-heavier built-in calls, and updates counters last;
the restore is gone. The regression test covers all 15 mutators, warmed up,
across 16 stack alignments, and reads hidden counters through the budget
left. Also: a combining mark after the table's leading `\u0020` escape is
escaped; `toString` no longer reads the overridable `size`.

### Migration

Callers whose names can hold anything (state-machine, cli-builder) now give
the graph index-based names such as `s0`, `s1`, and size its limits to their
own. See their changelogs.
