# MX04 — Mixed local compute reservations

The synchronous mixed local runner obtains buffer IDs from each endpoint.
It reserves one byte for a placed allocation immediately followed by a
non-constant compute that writes to that same tensor birth residency.
The executor-local dispatch still contains the full allocation before
the compute. The runner publishes the produced tensor residency only
after the dispatch acknowledgement.

Graph inputs, literals, constant outputs, and transfer destinations
reserve their full extents before upload. Any placed allocation without
the adjacent matching compute keeps its full reservation. The effect is
limited to the initial buffer request for a compute destination. Plan
admission continues to charge full tensor extents, and the dispatch
packet keeps its operation ordinals and timing mapping.

An endpoint refusal while replacing a placeholder aborts execution
through the existing dispatch error. The runner settles all owned
reservations and withholds output. A fresh call can retry after cleanup.
The allocator can hold the one-byte placeholder while installing the
full backing. Backend allocation rounding, deferred release, and
operator scratch have separate accounting.

Verify both directions of transfers and a host-materialized constant
alongside computation. Verify that the packet still declares all
required destination extents, returns the expected output values, and
maps device timings to the original placement indices. Refuse a
replacement before it takes effect and check cleanup and exact retry.
