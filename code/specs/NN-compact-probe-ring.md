# NN Compact Probe Ring

## Purpose

Provide a small, host-independent Python reference codec for tracking binary
probe outcomes over a fixed-size training window. Its wire storage and one
operation reservation remain bounded by a caller-selected logical byte budget
regardless of model size or number of steps. This is the first partial block of
#23772: Python object/interpreter overhead is measured separately, so the hard
total incremental-memory acceptance requirement remains open. Fixed payload
growth evidence does not establish a total Python memory cap.
The ring records whether each probe succeeded and the step and identity of the
run/probe set; it never stores model weights, gradients, per-weight outcomes,
or a growing event history.

## Wire format and accounting

The format is version 1, little-endian, and canonical. The 52-byte header is
laid out in this order: magic `NPRG` (4 bytes), version (u8, value 1), flags
(u8, zero), reserved (u16, zero), total byte budget `B` (u32), probe count `K`
(u16), capacity `C` (u16), head (u16), valid count (u16), run identity (16
bytes), and probe-set identity (16 bytes). Each of the `C` physical slots then
contains a step ID (u64) followed by `Q = ceil(K/8)` bytes of packed success
bits, with probe 0 in the least significant bit. A success bit of one means
success. Unused high bits in each probe bitmap are zero. Unoccupied slots have
zero step IDs and zero bitmaps. Wire length is exactly `W = 52 + C*(8+Q)`.

`K` is a strict integer in 1..256. Both identities are exactly 16 bytes.
`B` is a strict integer in u32 range. Capacity is the largest positive integer
`C <= 65535` for which `2*(52 + C*(8+ceil(K/8))) <= B`; this reserves one full wire
image for retained ring state and one full wire image for a simultaneous
export/serialization operation. Construction rejects budgets with no positive
capacity, and validates the calculation before allocating. The ring owns one
fixed `bytearray` of exactly `W` bytes; its live retained byte payload is `W`,
and its one-operation export reservation is `W`, so their sum is at most `B`.
`encode_into(buffer)` requires a writable contiguous caller buffer of exactly
`W` bytes and writes directly from the retained buffer without making another
full-wire temporary. The buffer is caller-owned but its required `W` bytes are
already reserved in the logical byte budget. The library does not retain it.
Any internal parent or cast memoryviews created for this operation are released
before it returns or raises. A caller may resize the supplied exporter after a
caught validation error, even while retaining that exception and traceback;
the library does not keep a temporary export alive through traceback state.
`iter_entries()` yields entries oldest-to-newest without building a history
list; at most one entry projection is live at a time. The iterator captures
the current window on its first advance. Once started, a successful append
or reset invalidates any entries still pending. The next advance raises
`RuntimeError` before reading another slot, even after a reset that reuses the
same identities and rebuilds the same last step. Rejected appends and resets
leave the iterator valid. This detects mutation between advances in sequential
use and provides no thread-safety guarantee. If a caller retains yielded entries,
those caller-retained objects are outside the ring budget and must be reported
separately. The ring makes no bound claim for them.
The iterator computes the oldest physical slot's byte offset once per
iteration. For each advance it uses a bounded byte cursor, stepping by one
slot width and wrapping to the first slot at the end of the retained
image. Each returned bitmap remains an owned, fixed-width bytes value.
There is no snapshot method that allocates an uncharged full-history copy.
Python object/interpreter overhead is outside the byte payload budget and must
be reported separately as measured peak `C(K,B)` overhead; it must never be
called a total-Python-memory bound. Caller copies beyond the single `W`-byte
export allowance are outside the accounted ring and must be reported
separately, not used to claim compliance.

`append(step_id, success_bitmap)` takes a strict u64 integer step ID and
exactly `Q` bytes (or an integer in `0..2^K-1`) for the full probe set; bools
are not accepted as integers. The integer bounds check uses the sign and
occupied bit count, without constructing a power-of-two threshold on append.
The exact-width byte path still checks unused bits. Step IDs strictly
increase within a run and cannot
wrap. Appending overwrites the oldest slot at capacity; head always identifies
the next slot to write, and head is zero in an empty ring. On an accepted append, the next head advances by one physical slot and wraps to zero only when it reaches capacity; valid count increases only while below capacity. This keeps append cursor advancement bounded to one step without general modulo or minimum operations for valid state. `reset(run_id, probe_set_id)` requires objects of exact type `bytes`, each
exactly 16 bytes; it validates both before mutation, keeps the same `K`, `B`,
and capacity, clears every slot and the last-step monotonic cursor by reusing
the existing buffer, and returns `None`. Identities are opaque labels; the
ring does not authenticate them or prove their meaning.
The canonical header owns the run and probe-set identity bytes. The ring
does not retain the caller's identity objects separately. Construction writes the full header. Reset preserves the immutable header
prefix through capacity and writes only the zeroed head and count and the two
validated identities. Append updates only head and count, and decode takes
ownership by copying the validated input into the reserved buffer.
These rules preserve v1 byte identity after every operation.
Decode checks the exact wire length, budget/capacity formula, version, reserved
fields, identities, head/count bounds, chronological step order, occupied and
unoccupied slots, and canonical bitmap padding before accepting data.
Truncated, overlong, malformed, unsupported-version, and overflow inputs fail
without partial state changes. All public integer arguments reject bool.

## Public API

The `coding-adventures-neural-probe-trace` distribution exposes `ProbeRing`
and `decode` from `neural_probe_trace`. `ProbeRing(budget_bytes, probe_count,
run_id, probe_set_id)` creates the bounded ring. `append(step_id,
success_bitmap)` records one full probe-set result. `iter_entries()` yields
`(step_id, success_bitmap_bytes)` pairs oldest-to-newest. `encode_into(buffer)`
writes the canonical representation and returns the number of bytes written.
`decode(data, *, max_budget_bytes=None)` returns a validated ring. The
optional `max_budget_bytes` is a strict integer in u32 range; bools and values
outside that range fail. When supplied, it is an independent reader admission
ceiling on the image's declared logical budget `B`: an otherwise valid image
with `B` above the ceiling is rejected before constructing or copying the
owned ring buffer. Equality is accepted. Omitting the ceiling preserves the
existing behavior. It does not change the v1 wire format or the ring's
declared budget. It limits restart allocation admission for the logical ring
budget only; hard total interpreter memory remains open. Decode checks input
length, fixed header fields and cursors before allocating the owned ring
buffer. For an exact built-in `bytes` input, decode also checks canonical
slots directly in the immutable image before constructing or copying the
ring. An invalid slot in that input requires no retained ring buffer. Other
buffer inputs, including read-only views that may alias mutable storage, use
the owned copy for slot validation. Both paths use the same slot rules and
error order. Slot validation visits occupied slots in chronological order.
For a scan with at least 32 occupied slots, one native batch reader per
nonempty physical span reads the step ID and last bitmap byte from a bounded
view. A wrapped full ring therefore uses two batch readers and carries the
previous step across their boundary. For a smaller nonempty scan, derive the starting byte position once, advance
by one fixed slot width, and wrap to the first slot only at the physical
wire end. The empty scan performs no slot reads.
The first invalid slot and the step-before-bitmap error order within each
slot remain observable. The span views do not copy any occupied payload.
An occupied slot with unused bits needs only its last bitmap byte. The
checked cursor rules require the occupied slots of a partial ring to form
a physical prefix, so all unused steps and bitmaps form a single suffix.
After validating the occupied prefix, check that this entire suffix is
zero with one bounded in-place byte count, without unpacking unused step
IDs or allocating a slice. Full rings validate occupied slots only and
have no unused suffix. The input wire image (`W`) plus
the new owned ring buffer (`W`) fits the reserved `2W`. The new
`bytearray` is initialized directly from the contiguous input view. The
decoded ring adopts that buffer and initializes its cursors from the
validated image. Fresh construction writes the full header; reset updates its mutable fields
in place, and decode keeps the copied header. There is no intermediate wire-sized object.
Decode releases its temporary input views after the copy and before checking
the owned slots, or before propagating an earlier error. A
caught validation error and its retained traceback do not keep the caller's
buffer exported by decode. Any memoryview supplied by the caller remains
caller-owned. Reset clears only the occupied physical slot prefix using
fixed-size zeroing scratch independent of capacity. Each clearing chunk is
at most 1,024 bytes. A partial ring already has an all-zero unused suffix,
a full ring uses the entire slot region, and an empty ring has no slot bytes
to clear. Every successful reset still produces the canonical empty header
and changes the iterator's reset marker.
These storage rules leave the v1 image, validation, capacity and reservation
unchanged. A CPython `tracemalloc` regression compares preallocated-input
operations at small and large capacities, separating decode's required output
buffer from temporary growth. This diagnostic measures traced allocation,
while the total incremental interpreter-memory requirement remains open.

Public types
document byte ownership, identity constraints, capacity, and memory accounting.

## Boundaries and verification

The core is in-memory only and has no filesystem, environment, process, clock,
randomness, network, or stream dependency. `required_capabilities.json` is an
empty manifest. Normal model, optimizer, and checkpoint memory are separate
costs; the ring does not copy them. The Python package includes BUILD,
`pyproject.toml`, README, MIT license, and sharded changelog.

Tests compare an independent reference encoder/decoder, exercise seeded
round-trip properties and malformed-input controls, and cover empty/full,
multiple wraps, restart and identity handling, versioning, truncation, and
integer boundaries. Long-stream checks at 1,000, 100,000, and 1,000,000
appends verify the one `W`-byte retained buffer and bounded measured Python
peak overhead while step count grows. Coverage target is at least 95% lines
and arcs, with no exclusions.
This package is not a VM observer; that belongs to a separate feature. It does
not change the NN59 bundle.

Warehouse-Branch: `codex/nn-probe-ring-2732b3c9-94e6928d-fbcb-430a-b02b-8751becfefaa`. Warehouse-Parent: `main@e389e2b79514d4fb9f850d19f7451648d900a7d3`.
