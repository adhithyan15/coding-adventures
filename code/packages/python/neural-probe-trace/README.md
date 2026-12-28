# Neural Probe Trace

`coding-adventures-neural-probe-trace` stores a bounded window of fixed probe
set outcomes and step IDs. It is an in-memory component for training systems;
it does not observe a VM or retain model, optimizer, or gradient data.

```python
from neural_probe_trace import ProbeRing, decode

ring = ProbeRing(4096, 12, b"run identity 000", b"probe set id 000")
ring.append(1, 0b1011)
for step_id, bitmap in ring.iter_entries():
    print(step_id, bitmap)

wire = bytearray(ring.retained_bytes)
ring.encode_into(wire)
restored = decode(wire)
```

The budget covers the retained canonical wire image and one equally sized
export/decode reservation. Python object overhead depends on the runtime and
is measured separately. This reference codec is a partial implementation of
#23772; its hard total incremental-memory requirement remains open. A logical
payload budget is not a total Python memory cap. `iter_entries` yields one result at a time; callers
that retain yielded objects own those additional allocations. Run and probe set
identities are opaque 16-byte labels, not authentication credentials. The canonical
header stores their bytes without retaining the caller’s identity objects.

`ProbeRing` accepts a u32 byte budget, 1–256 probes and exact 16-byte IDs.
Budget capacity is computed from the v1 wire format and reserves two wire
images. `append` accepts a u64 strictly increasing step and either a packed
bitmap integer or exact-width bytes. `reset` validates replacement IDs before
clearing the existing storage in chunks of at most 1,024 bytes. `encode_into`
requires an exact-size writable contiguous buffer. `decode` rejects malformed
and noncanonical wire images and transfers validated bytes into the reserved
output buffer without a third wire-sized temporary. Its optional keyword-only
`max_budget_bytes` ceiling rejects images whose declared logical budget exceeds
the supplied strict u32 limit; this restart admission check is not a total
interpreter-memory cap. The allocation regression
measures operation scratch separately from the existing buffer and decode
output reservation.

The package has no host capabilities or runtime dependencies. It fits beside
the neural network and graph VM Python packages as a compact trace utility.
