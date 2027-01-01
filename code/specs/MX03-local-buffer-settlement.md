# MX03 companion: settlement for owned local buffers

[MX03](MX03-executor-protocol.md) acknowledges a free with `BufferFreed`.
When a reply is lost, the caller cannot tell whether the executor removed a
buffer. A request's correlation ID identifies its reply, and the existing
buffer ID may be used for another allocation. This companion defines an
opt-in, synchronous, in-process API for allocation, byte I/O, and release
where the owner can answer a later settlement query.

## Ownership and admission

`LocalBufferPool` owns a fixed table of 1–1024 slots and a caller-selected
total payload cap of 1 byte–64 MiB. All allocations made through that pool
share this cap. Admission checks the remaining bytes and finds a vacant
slot before calling the allocator. Zero-byte allocations are rejected.
The reported charge counts the requested payload sizes for live, refused,
and unresolved allocations. It excludes allocator overhead, caller-owned
byte slices, and storage owned by other endpoints.

A `LocalBufferTicket` is an opaque, clonable local value carrying pool
identity, slot, and checked generation. Each successful allocation
increments that slot's generation. A slot is retired at generation
exhaustion. An earlier or foreign ticket fails before consulting storage.
Tickets have no wire representation and expose no executor `BufferId`.

`LocalBufferPool::cpu` stores zero-initialized host bytes.
`LocalBufferPool::with_allocator` takes a trusted factory that transfers
exclusive ownership of an allocation of exactly the admitted length.
The allocation supports byte reads and writes while live or after a
definitive refusal. Caller slices can be copied through checked offsets.
Opt-in `view` and `view_mut` borrow a checked byte range directly from that
same allocation. Identity and state checks precede range checks and native
backing access. An empty view at the end of the allocation is valid.
Borrow lifetimes prevent release, slot reuse, or overlapping mutation while
a view is in use. Views carry no raw handle or graph dispatch authority and
are for synchronous in-process access. Adapters must own and settle pending
native dispatch independently before allowing a host byte view.

## Release and settlement

| Recorded state | Charge | Caller action |
| --- | --- | --- |
| `Live` | Full size | Start release or use bytes. |
| `Released` | Zero | Read or replay the receipt. Acknowledge it to recycle the slot. |
| `Refused` | Full size | Use bytes or explicitly retry after the owner confirms no effect and no outstanding release. |
| `Unresolved` | Full size | Query or ask the owned allocation to settle. Byte I/O and another release attempt are blocked. |

`release` starts the first attempt. Repeated calls return its latest
recorded outcome. `release_status` reads that outcome without contacting
the backend, even when delivery of the original result was lost.
`retry_refused` starts a new attempt only from `Refused`.
`settle_release` asks the same owned allocation for a terminal outcome
only while `Unresolved`. Settlement checks do not submit a second
release. They may return `Unresolved`, definitive `Refused`, or
terminal `Released`.

The owner records the outcome before returning it. On `Released` it
drops the owned backing resource and returns its payload quota once. A
tombstone occupies its slot until `acknowledge_released`. The next ticket
for that slot has a different generation. An allocation whose outcome is
`Refused` or `Unresolved` cannot be acknowledged or silently evicted.
A client that abandons a ticket can leave the pool full until the owner
settles it or destroys the entire pool.

The trusted factory and allocation methods are synchronous, return
without unwinding, and cannot reenter the pool. A factory reports
allocation failure without transferring any live resource. The
allocation object owns authoritative release settlement and any native
operation identity. Its destructor must synchronously reclaim any
remaining owned resources and return without unwinding, including if
the entire pool is dropped during an unresolved attempt.

An allocation may use the default `Released` result and complete
release in its destructor, as the built-in CPU allocation does. An
adapter can also complete the native release before returning
`Released` and let the destructor reclaim the remaining wrapper
resources. In both cases destruction finishes before the terminal
receipt becomes available and the charge is returned. A Metal adapter
that owns an unaliased CPU-visible `MetalBuffer` and never submits it can
use synchronous drop. Pending queue work needs backend-specific
settlement before it can participate. Ordinary byte probes and legacy
transport replies do not certify a terminal disposition.

## Compatibility and checks

Existing MX03 frames, request tags, response tags, raw executor buffer
semantics, and `LocalTransport` stay on their existing entry points.
This pool covers only the buffers it owns. Its cap does not represent
raw or placed dispatch, native scratch, or all memory on a device.

Check discarded successful replies, explicit refusal and retry,
indefinitely unresolved outcomes, both terminal settlement results,
stale/foreign tickets, last-generation exhaustion, receipt retention,
neighbor byte isolation, and shared pool quota. Replay the same byte
fixture against real host and isolated Metal allocations. Keep legacy
MX03 frame and transport tests active.
