## Unreleased - the requires graph comes from an injected factory

### Changed

- `src/flag-graph.ts` no longer names the concrete `Graph` class in its interface.
  `FlagGraph.graph` is a `RequiresGraph`: the five things the requires graph is asked
  (`addNode`, `addEdge`, `hasCycle`, `transitiveClosure`, `size`). The graph is made
  by a `RequiresGraphFactory` parameter whose production default, `newRequiresGraph`, is
  `new Graph(options)` (CLAUDE.md rule 16).
- `buildFlagGraph(flags, caps?, makeGraph?)`, `new FlagValidator(flags, groups, makeGraph?)`
  and `new SpecLoader(text, { graphFactory })` take the factory. Nothing else changes for a
  caller that passes none.

### Why

So that tests can hand cli-builder the directed-graph test kit's graphs (VER37 section 5.8),
which shatter everything the directed-graph contract leaves unspecified. Running the flag-graph
tests under the kit found no reliance on unpromised behaviour: cli-builder reads only
`hasCycle()`, and sorts `transitiveClosure` results by flag index itself. What the kit did
expose is the type: `FlagGraph.graph` was declared as the class `Graph`, so no other graph
could be injected; it is now the narrow interface.

- `SpecLoader` takes `graphFactory` only as an own function property; an
  inherited one (a polluted `Object.prototype`) or a non-function is ignored.
