# MX04 — Bounded preparation of literal broadcasts

A caller that has selected a [matrix executor profile](MX04-compute-runtime.md)
can ask `matrix_runtime::materialize_literal_broadcasts` to prepare
an owned MatrixIR graph before placement. This opt-in operation is
separate from the normal cost-based planner.

If the profile supports Broadcast, does not support Const, or the graph
has no Broadcast operation, the pass returns without validating or
changing the graph. For a target supporting Const but not
Broadcast, a broadcast is eligible only when its input directly
names a declared literal or the result of a preceding Const and the
expanded tensor is nonempty and fits the target's dtype, rank and
dimension limits. Dynamic operands and inputs produced by other
operations stay in the graph for normal planning. Static broadcast
chains are not implicitly evaluated.

## Layout and bindings

The operation copies literal elements as dtype-sized little-endian
byte groups. Target coordinates on an input axis of size one read
coordinate zero. Other axes preserve their coordinates. Row-major
order is shared with the CPU byte-broadcast implementation. For
example, the two F32 words `[-0,+0]` at shape `[2,1]` become
`[-0,-0,-0,+0,+0,+0]` at shape `[2,3]` with the two zero signs
preserved exactly.

Each replacement appends one expanded literal and changes the
Broadcast operation to a Const producing the original output
TensorId. All existing tensors, constants, graph input and output
bindings and other operations are preserved. The pass rejects
ambiguous or inconsistent tensor definitions, including a graph
that gives a tensor multiple producers or that declares a different
shape for a literal in its tensor table. There are no new wire tags
or runtime capabilities.

## Bounds and errors

The caller supplies a `LiteralBroadcastBudget` for newly added
literal bytes and index work. Hard ceilings are 8 MiB of literal
bytes, 2,097,152 index steps and 1,024 new literals per graph.
One element costs `max(1, rank)` index steps. This accounts for
expanded bytes only. The original output tensor and its allocation
already existed in the graph. All counts and fresh IDs are checked
before any bytes are expanded. During preparation, a malformed graph,
exhausted budget, or unsuccessful buffer reservation returns an error
and leaves the original graph and its existing literals unchanged.

The report contains the number of replacements, newly added bytes,
and index work consumed. A prepared graph may still require a
different placement when other operations are unsupported or when
the selected target does not win the normal cost model.
