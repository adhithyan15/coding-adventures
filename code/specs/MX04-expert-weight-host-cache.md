# MX04 companion for expert weight host caching

A caller assigns one `matrix_runtime::expert_weights::ExpertWeightCache`
to one model. It names immutable weight payloads by expert index and
generation. A changed payload uses a new generation. The read callback
owns source selection and content verification.

## Lookup

The requested byte extent must be positive. A cached key requires the
same extent as its admitted payload. A matching lookup touches the entry
and borrows its bytes through the cache's mutable borrow. An extent
mismatch preserves its recency. Both paths leave the reader untouched.

On a miss, the cache refuses an extent larger than its byte cap before
calling the reader. An extent above the addressable slice length also
leaves existing entries intact. Otherwise it evicts least-recently-used entries until
the requested extent fits. It then gives the reader one mutable slice of
exactly that extent. The callback returns a byte count or a source error.
An exact count admits the payload as most recently used. A source error
or any other count discards it. Evictions made to start a fill remain in
effect if allocation or fill fails.

## Accounting

The byte cap covers the logical payload bytes of retained entries and
the one in-progress fill. Mutable access serializes fills and ties the
borrowed result to the cache. Eviction precedes buffer allocation, and
the prepared extent fits within the remaining budget throughout the
callback. Allocator overhead, entry bookkeeping and any callback-owned
storage have separate costs. The callback is the host I/O boundary.
