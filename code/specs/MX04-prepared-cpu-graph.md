# MX04 — Prepared ordinary CPU graph execution

`matrix_cpu::PreparedCpuGraph::prepare(&graph, max_reservation_bytes)`
plans an ordinary MatrixIR graph once through the same CPU planner as
`run_graph_on_cpu`. Preparation validates the placed graph, checks the
CPU tensor size limit, and records one reservation for each distinct tensor
placement address. Inputs and outputs retain declaration order, including repeated
references to the same output. A repeated output may read the same
placement more than once. Zero-byte tensor reservations and their
corresponding payloads are valid.

The caller supplies a reservation byte cap from zero through the existing
4 GiB maximum. The charge is the sum of the planned tensor reservation
extents, including inputs, constants, intermediates and outputs. The
first tensor descriptor at a placement supplies the reservation extent.
An inactive descriptor can share an address with a live tensor. Repeated
references share their reservation, and input uploads follow their
ordinary order. The cap describes that plan's reservation bytes. Process memory can also include
dispatch metadata, request and reply bytes, and executor temporaries.
Preparation does not allocate an executor or tensor buffers.

Preparation owns the ordinary placed graph, its constants and the fixed
input and output extents. The source MatrixIR graph can be edited or
dropped afterward. This form admits CPU placements whose required
upload, schedule and output extents fit their reservations. Source
constant descriptors must match their tensor-table entries before
planning. Each pre-reserved buffer
uses the identity that the fresh CPU executor assigns in allocation order.
That allocator starts at ID 1 and increments for each explicit
`AllocBuffer` request. Preparing a graph fixes those expected IDs.
Ordinary placed allocations and releases remain in the dispatched graph.

`PreparedCpuGraph::run(inputs)` accepts little-endian byte vectors in
input order. It checks the input count and each declared extent before
issuing any request. Each call owns a fresh CPU executor. It reserves
buffers, uploads constants and inputs, sends an ordinary dispatch, and
downloads outputs in order. It checks the allocation identities, upload
buffer echoes, dispatch job echo, and download buffer and byte extent.
Any refusal or mismatched response ends that invocation. The complete
output vector is returned only after every download succeeds. Dropping
that invocation's executor and any partial output vectors isolates a
subsequent call from prior failures. The prepared graph holds no mutable
executor state.

The existing `run_graph_on_cpu` entry point first checks input count,
then plans, applies its fixed total cap, and checks input payload extents.
Its execution remains an ordinary one-shot call.
