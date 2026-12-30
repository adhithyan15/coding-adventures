# Bound Metal command buffers in matrix graph dispatch

[MX03](MX03-executor-protocol.md) defines the synchronous graph dispatch result.
On Apple devices, the matrix executor may record multiple Metal compute
passes before committing a command buffer. Each pass binds the concrete
buffers and pipeline while recording. The normal tracked command buffer
retains those resources and resolves dependencies between passes.

A submission contains at most 64 compute passes. Before retiring buffers past
256 allocations or 64 MiB of requested storage, the executor completes the
pending submission. Replacing or freeing a logical buffer ID retires the
current allocation. A replacement begins with a new allocation even when a
previously recorded pass still refers to the old allocation.

Before the CPU reads or writes graph data, the executor completes the
pending submission. This includes transfers, constant writes and operations
that copy bytes in shared memory. Graph dispatch finishes all pending
commands before returning success or allowing output downloads. The usual
per-operation timing entries remain in their original operation order.

An encoder creation or pre-submission error discards its uncommitted command
buffer. A submitted command buffer must report successful completion before
dispatch succeeds. A failed dispatch retains the job identifier and follows
the existing runtime error protocol. Previous submitted work or intervening
host operations can have taken effect. Buffer release and a new graph
dispatch remain available to the caller after an error.

These rules apply to the matrix graph dispatch path. The public immediate
Metal queue API retains its synchronous behavior for existing direct callers.

See [Metal resource synchronization](https://developer.apple.com/documentation/metal/resource-synchronization)
and [command buffer status](https://developer.apple.com/documentation/metal/mtlcommandbuffer/status).
