# MX04 — Logical buffer admission for a local graph

One local execution reserves an executor buffer ID for every tensor. Inputs
and constants reserve their declared byte sizes. An output initially reserves
one byte to obtain its ID, then a placed Alloc installs the declared tensor
extent during dispatch. The existing local graph keeps every tensor through
readback. Its logical resident tensor charge is the sum of its validated
declared extents, including intermediate and result buffers.

Expose the initial reservation total and the resident tensor charge through
`local_graph_storage`. Use the same graph, input and capability validation as
execution. The storage query does not contact an executor.

`local_graph_storage_from_descriptors` offers the same accounting before input
payloads are materialized. It checks the graph, tensor extents, constants and
executor capabilities using the same validator as the other entry points.
The caller can plan input paging against those requirements. Execution still
validates actual input count and byte lengths before any endpoint request.
The descriptor query grants no reservation and assumes the caller supplies
the same graph and executor profile when it executes.

`run_local_graph_with_budget` additionally checks the resident tensor charge
against the caller's available logical bytes before any endpoint request.
The exact charge fits. A smaller budget returns `BudgetExceeded` with both
byte counts, an empty unconfirmed-release ledger and no endpoint traffic.
Malformed graph or input failures retain their existing validation order.
The graph uses the usual allocation, upload, dispatch, readback and release
path after admission. `run_local_graph` keeps its original limits and behavior.

The caller owns reservation and concurrency policy across requests and devices.
The charge models resident tensor extents. Backend operator scratch, replacement
overlap, driver allocation rounding, staging and host-side buffers require
separate evidence and accounting.

Test a graph whose initial reservations fit but whose declared extents exceed
the budget, including the exact boundary and the one-byte deficit. Verify pure
inspection, rejection without endpoint calls, and normal cleanup and exact
CPU and Metal output after retry. Compare the reported charge with explicit
input, constant and dispatch allocation extents.
