# NET08 — Deterministic Network Link Simulation

## Purpose

NET08 defines a small, language-neutral link simulator for transport-layer
lessons and conformance tests. It lets a caller replay packet loss, delay,
duplication, and reordering without host sockets, threads, sleeps, or random
number generators. The simulator is an optional layer beside the D17
`NetworkWire`; it does not change that class or its immediate FIFO behavior.

The initial native implementation is additive to the Python D17 package. The
JSON scenarios in `fixtures/network-simulation-v1/` are the shared contract for
future language ports.

## Contract

The link has endpoints `a` and `b`, and two independent directions. Sending at
endpoint `a` targets `b`; sending at `b` targets `a`. A finite virtual clock
starts at tick zero; every scenario begins at tick zero. Ticks are abstract integer units, not seconds. The allowed
clock range is `0..2^53-1` inclusive, matching the exact integer range of JSON
numbers in every target language.

Each send supplies an explicit impairment record:

* `drop` is a Boolean. A dropped frame creates no delivery event.
* `delay` is an exact integer from zero through `2^53-1`. It is added to the
  current clock to determine the delivery tick; overflow is an error.
* `copies` is an exact positive integer from 1 through `65,535`. A value of 1
  sends one copy; larger values add duplicates. A dropped send has no copies.

There are no defaults in the cross-language JSON contract: every send names
all three impairment fields. Python's `LinkImpairment` may provide convenient
defaults of `false`, `0`, and `1`.

`advance_to(tick)` moves the clock forward or leaves it in place. Moving
backward, using a non-integer (including Boolean), a negative tick, or a tick
above the clock limit is invalid. A due frame is observable only when its
delivery tick is no later than the current clock. `receive(endpoint)` returns
the earliest ready frame for that endpoint, or null when none is ready. A
receive removes exactly one copy. `has_data(endpoint)` has the same readiness
rule without removing a frame.

Every accepted send receives one monotonically increasing global sequence
number, including dropped sends. Each duplicate is a distinct delivery event.
Among ready events for a given receiver, order is ascending by
`(delivery_tick, send_sequence, copy_index)`, where copy indices start at zero.
Thus equal-tick events preserve send order and duplicates preserve their own
order. Different delays can make a later send arrive first, which is the
specified reordering mechanism. The two receiving directions share the global
sequence counter but are read independently.

The trace is an append-only list of immutable records. An accepted send emits
`send` with its sequence, source, current tick, drop flag, delay, and copy
count. Each receive that returns a frame emits `deliver` with sequence, copy
index, receiver, delivery tick, and lowercase hexadecimal frame bytes. Empty
receives and clock advances emit no trace record. Dropped sends emit the send
record only. Trace ordering follows operation order; no delivery record is
created merely because time advanced.

V1 limits a frame to 1 MiB, pending copies to 100,000, aggregate pending frame
bytes to 64 MiB, trace records to 1,000,000, aggregate delivered frame hex to
64 MiB, and send sequence numbers to `0..2^53-1`. A send is rejected before
changing state if the frame, impairment, due tick, sequence, pending-copy
count, pending-byte count, or trace capacity would exceed a limit. This
preflight is atomic: rejected sends consume no sequence number, queue space, or
trace slot. Each delivered copy frees one pending slot and its frame bytes and
uses one trace slot plus twice the frame length in trace bytes. If either trace
limit is full, a ready receive is rejected atomically and leaves its frame
queued. These fixed bounds prevent accidental unbounded allocation and are
shared by all language ports.

A port may let a caller lower a resource limit for one link, never raise it.
The Python port takes optional constructor keywords for the pending-copy,
pending-byte, trace-record and trace-byte limits; the value in force is the
smaller of the built-in and the given one, and a non-positive or non-integer
value is an argument error.

Frame values must be immutable byte strings. Inputs are stored as bytes and
returned as bytes without modification. Integers use exact integer semantics:
Boolean values are rejected even though some languages treat them as integers.
Invalid endpoint names, frame types, impairment records, and out-of-range
values fail immediately with the language's documented argument error. An
invalid operation does not change clock, sequence, queues, or trace.

## JSON fixtures

`fixtures/network-simulation-v1/schema.json` describes the fixture format.
`cases.json` contains executable scenarios: ordered operations,
and expected receive results, readiness, final clock, and trace. `invalid.json`
contains malformed operations that must be rejected. Native
conformance tests must assert the required case IDs declared in the schema,
then execute every valid and invalid vector; discovering zero vectors is a test
failure.

An operation is one of:

* `send`: endpoint, hex frame, and complete impairment record.
* `advance`: target tick.
* `has_data`: endpoint and expected Boolean result.
* `receive`: endpoint and expected hex frame or null result.

## Non-goals

NET08 does not implement a physical medium, NICs, routing, checksums, TCP
retransmission or receive buffering, UDP semantics, QUIC, congestion control,
random impairment, physical MTU behavior, bandwidth, packet fragmentation,
host networking, or wall-clock scheduling. A future TCP lesson must supply its
own timers and receiver state on top of this link. In particular, D17's current
TCP implementation is not made end-to-end reliable by adding this simulator.

## Versioning

Fixture family `network-simulation-v1` is immutable once used by multiple
language ports. Behavior changes require a new fixture version and explicit
compatibility plan.
