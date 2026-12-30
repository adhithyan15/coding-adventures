# CPU operand residency during a placed dispatch

The CPU executor follows the ordered `PlacedOp` stream defined by
[MX02](MX02-compute-ir.md). Its buffer store is local to the CPU.
The caller or runtime owns movement between distinct executors.

Inputs and constants start at their declared bindings. The tensor table
records the placement at which each compute result is produced. An
operand read uses its live placement at that point in the stream.
A successful compute publishes its result at its declared placement.

A CPU-local transfer copies the logical tensor from its current binding
to the given destination. Subsequent reads use that destination. The
previous binding can then be freed and reused for a different tensor.
Freeing a buffer removes bindings still referring to it, while bindings
already moved to another buffer remain live. A later allocation at the
same buffer ID does not by itself restore any earlier binding. An
operand reads its declared byte extent, even in a larger allocation.

Transfers and compute operate on the CPU store. A transfer's source
must match the named tensor's live binding and its byte count must match
the tensor's declared shape and dtype. A failed read or copy leaves the
binding unchanged and returns a dispatch error, with no later operation
executed. A dispatch begins with fresh logical bindings.
