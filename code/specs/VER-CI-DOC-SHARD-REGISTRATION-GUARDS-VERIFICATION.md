# P0 doc-shard registration guards

Issue: https://github.com/adhithyan15/coding-adventures/issues/24451

Base: `main@9119462e0e3f035076b58e817769a7582c0b1221`. At this base,
`doc-shard.test.ts` is blob `908f2cca43d87412ab72f478d442f365578e40e9`,
the Books workflow is blob `8819d4cb236c4ded58aa8257a9a3f80b8db6ef32`,
and the doc-shard registry is blob `bd3370dd2699f9aaea05096c129783c48a50dd46`.

## Contract

The full 1,041-test doc-shard suite fails four registration guards when the
new Elixir graph plan is present: a per-plan minimum shard count and the Books
workflow's append-only shard glob, tracked-monolith path, and shell line
continuation. The six already queued C#, Ruby, Kotlin, C, Dart and OCaml graph
changelog migrations lack the same guards. This prerequisite changes the
guards, not those six reviewed warehouse heads or their changelog content.

Use exact per-path floors under the existing strict
`fromShards.length > floor` assertion: C#, Ruby, Kotlin and Dart graph have
three shards each and floor 2; C and OCaml graph have two each and floor 1;
Elixir graph has one and floor 0. Preserve the global default floor 10 and
all pre-existing entries. Add all seven shard globs and all seven tracked
monolith paths to the Books workflow, preserving the existing append-only
checks and every shell continuation. Do not broaden CI selectors or alter the
doc-shard registry in this prerequisite.

## Verification and handoff

The exact Elixir feature tree reproduced four failures in the 1,041-test
Vitest suite (log SHA-256 `2006a58c7eee99c348bc0661fb200fe52346cd433021a2d891a99e54f4a1e4a4`). On the
separate main-rooted guard tree, run the complete doc-shard Vitest suite,
compiled doc-shard checks, CI-S20, sync-boundary and corpus validation. Then
synthetically merge the guard with the six unchanged queued heads and held
Elixir feature, verify each registered plan and exact shard glob/path, and
run the full test suite on that combined tree. Audit validated normal planner
flags, including optional build-tool ports, and bound claims to executed
trees. Independently review staged spec, source, results, security and exact
CI-S19 head before remote push. Use one formal queue request through the
designated parent poster only after exact remote preflight; preserve the
withdrawn warehouse heads for restack after this prerequisite lands.
