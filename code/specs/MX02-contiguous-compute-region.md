# MX02 — Contiguous compute region admission

A scheduler can call `ComputeGraph::check_contiguous_compute_region(range, executor)`
before proposing a checked command for part of a placed graph. The range indexes
`ComputeGraph::ops` with an inclusive start and exclusive end. It must be nonempty
and fully in bounds. The graph is evaluated with the existing ComputeIR validator.

Every selected record must be a Compute on the requested executor and a non-Const
MatrixIR operation. All allocation, transfer and release records stay outside.
An endpoint must separately attest that the members actually use its native
path. ComputeIR records placement and has no host-versus-native execution bit.

At the start of the range, each required external tensor must have one unambiguous
current physical binding in the placement. The check follows prior transfers,
allocations, releases and Compute writes. The placement address is the pair of
executor and buffer IDs. Distinct tensors writing the same address in one
allocation generation make that storage ambiguous until release. Repeated
ingress of the same logical tensor is ambiguous at the affected bindings.
A transfer carries any source ownership ambiguity to its destination. Reads
of tensors produced earlier in the region use their new bindings.

Each selected write must define a tensor ID that has never been bound earlier
and must target storage reserved by an earlier allocation. The reservation must
be unwritten in its current allocation generation. An explicit release followed
by another allocation can start a new generation at the same address.
A write to an input, an earlier result or any otherwise occupied destination
is refused. These rules exclude in-place updates, hidden alias dependencies,
and logical rebindings inside the region. They also reject an aliased write
even when the other logical alias does not appear in the selected operations.

Success returns unique external bindings in first operand occurrence order
and the complete list of staged write destinations in placed order. The latter
includes intermediates and is a write set, not a list of graph outputs.
A failure is typed. The check visits range bounds first, ordinary graph validation
second, then selected operations in placed order. Per member it checks record kind,
executor and Const, then operands in their declared order, then the logical output
and its destination reservation.

The result describes the graph schedule and claims no execution authority. The
endpoint still validates its supported operations and byte extents, owns real
physical retention and temporary resources, preserves member order, and checks
completion before making results visible or advancing into the suffix. The helper
does not change placement, packet encoding, runtime publication or wire format.

Each call first validates the entire graph. Then it walks the prefix and the
selected range. The additional ownership work uses lookup tables for tensor
bindings and allocation generations. A release removes an address from the
allocation table while leaving logical ID history intact. Unused descriptor
rows and descriptors of future values do not reserve an address. This API
checks a prepared placement with a preallocated region. Schedules with
allocations between Compute records need their own explicit preparation step
before they can pass this check.

## Checking ordered disjoint regions

A scheduler with a fixed list of ranges can call
`ComputeGraph::check_disjoint_compute_regions(&[(range, executor), ...])`.
The method borrows the graph and request list for the lifetime of its report.
The report exposes both borrows and one outcome per request in request order.
Each outcome has the same type, binding order and error precedence as the
single-region check on that graph and request. Touching ranges are allowed,
as are gaps and different requested executors.

The method first checks every request in order. Empty or out-of-bounds
intervals report `InvalidRange` with their request index. A start before
the preceding end reports `NotMonotoneDisjoint` with its request index.
The first malformed request rejects the list as a whole. An empty list
returns an empty report immediately.

With a nonempty well-formed list, the ordinary validator runs once over
the entire graph, including the suffix after the final request. A graph
validation error is returned in every outcome. For a valid graph, ingress
ownership is initialized once and the original placement is replayed in
order through the end of the final region. In each region the check stops
at its first refusal, but replay still applies the refused record and the
rest of that region. A later request therefore starts with the same
canonical history as a standalone check.

Replay retains allocation generations, ambiguous occupancy and ever-bound
tensor IDs across regions. A transfer leaves its source address occupied
until release. Each range starts with an empty set of observed tensor IDs.
A verified read of an ID for the first time adds it to the set and lists
its external binding. A successful write adds its fresh output ID to the
same set, so later reads of that staged value skip the external list.
Reads still check ownership before consulting the set. A value from a
previous range is an external input if its binding is unambiguous at its
first read in this range.

Each record through the last selected end participates in one ownership
transition. Each selected record is checked at most once. Those bounds
describe the additional replay and admission work. The unchanged graph
validator still has its own costs, including scanning current bindings
during a release. Endpoint execution, retention and completion are subject
to the same separate qualification as in the single-region check.
