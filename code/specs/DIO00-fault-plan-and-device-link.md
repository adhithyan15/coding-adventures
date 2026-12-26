# DIO00 — Fault plans and device links

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on D12 and
[DIO01](DIO01-mono-clock.md). Specified-only adapters:
[DIO02](DIO02-packet-link-adapters.md), [DIO03](DIO03-tcp-link.md),
[DIO04](DIO04-ble-link.md), [DIO05](DIO05-serial-link.md).

Two crates, both content-agnostic: they never learn what a printer, a document
or a job is.

| Part | Crate | Layer | `no_std` | Status | Milestone |
|---|---|---|---|---|---|
| A | `fault-plan` | test support, used by every fake | `no_std + alloc` | build | 1 |
| B | `device-link` (was `byte-transport`) | link (L3 in PRN00) | `no_std + alloc` | build | 1 |

Both are `#![forbid(unsafe_code)]`, declare `"capabilities": []` in
`required_capabilities.json`, and target 95% line coverage. The verification
bar (E0 to E5 and labels) is the one in PRN00.

## Part A — `fault-plan`

### Purpose

The one mechanism every fake uses to decide when to misbehave, deterministic and
traceable. The pattern follows `FaultInjectingObjectStore` in
`vault-pm-storage` (a queue of one-shot, operation-scoped faults).

Dependencies: `rng`. `rng` uses no `std` item today but does not declare
`#![no_std]`; adding that attribute is part of this work.

The simulated clock that earlier drafts put here now lives in `mono-clock`
(DIO01). `fault-plan` knows nothing about time: an effect such as "slow" is a
value the *fake* interprets against its own clock.

### API

```rust
pub struct FaultPlan<Op, Effect> { /* queue, random source, trace, counters */ }

impl<Op: Copy + PartialEq, Effect: Clone> FaultPlan<Op, Effect> {
    pub fn new() -> Self;
    pub fn random(seed: u64, per_mille: u16, table: Vec<(Op, Effect)>, max_faults: u32) -> Self;
    pub fn queue(&mut self, op: Op, effect: Effect);
    pub fn queue_after(&mut self, op: Op, skip: u32, effect: Effect); // fire on matching call skip+1
    pub fn next(&mut self, op: Op) -> Option<Effect>;
    pub fn pending(&self) -> usize;
    pub fn calls(&self) -> u64;
    pub fn trace(&self) -> &[TraceEntry<Op>];
}
pub struct TraceEntry<Op> { pub call: u64, pub op: Op, pub injected: bool }
```

Order of `next(op)`: (1) the oldest queued fault for `op`, once its skip count is
used up (an earlier queued fault for the same `op` blocks later ones); (2)
otherwise, if random, draw from `rng::Pcg32`: with probability
`per_mille/1000`, pick uniformly among table entries for `op`; (3) else `None`.
`per_mille` above 1000 is treated as 1000. `max_faults` bounds random faults so
a run always terminates. A queued fault starts counting its skips only once it
is the oldest queued fault for its `op`. The trace keeps the first 4096 entries
(`TraceEntry::call` counts from 1); `calls()` keeps counting past that. There is no error
type: no input is invalid.

`calls()` exists for crash-point enumeration (DQ00, DQ02, DQ04): a test runs
once to count calls, then reruns with `queue_after(op, i, ..)` for every `i`.

### Properties

| ID | Property | Mutant |
|---|---|---|
| FP-P1 | queued faults for one op fire once, in order | LIFO |
| FP-P2 | a fault for op A never fires for op B | ignores `op` |
| FP-P3 | same seed and calls give the same trace | random source not reseeded |
| FP-P4 | at most `max_faults` random faults | off by one |
| FP-P5 | `queue_after(k)` fires exactly on matching call k+1 | counts non-matching calls |

E4: byte-decoded operation sequences against a `Vec` model, 100,000 cases.
Hostile: `skip = u32::MAX`, empty table, `per_mille = u16::MAX`. E5: the
`per_mille` threshold test is a Warrant candidate; the rest is
`not-yet-provable` (stateful container).

## Part B — `device-link`

### Purpose

The pipe to one device, with deadlines. There are two shapes, because treating
a packet transport as a stream hides its size limit, and treating a stream as
packets invents boundaries that are not there.

| Shape | Examples |
|---|---|
| `ByteLink` | USB printer-class bulk pair, CDC-ACM, UART/RS-232, RFCOMM, TCP |
| `PacketLink` | BLE GATT write/notify, USB interrupt endpoints, UDP |

Protocols that are request/response at a higher level (IPP over HTTP) are not
links; they use a `ByteLink` underneath.

Dependencies: `mono-clock`, `fault-plan` (only with feature `fake`).

### API

```rust
pub trait ByteLink {
    /// Writes all of `data`, or says how far it got.
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError>;
    /// Returns 1..=buf.len() bytes, or Ok(0) meaning "nothing yet".
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError>;
    fn properties(&self) -> LinkProperties;
    /// Idempotent. Later reads and writes return `Closed`.
    fn close(&mut self) -> Result<(), LinkError>;
}

pub trait PacketLink {
    fn max_payload(&self) -> usize;                      // at least 1
    /// Sends exactly one packet. Longer than max_payload: TooLarge, nothing sent.
    fn send(&mut self, packet: &[u8], wait: Wait) -> Result<(), LinkError>;
    /// Receives exactly one packet; Ok(0) = nothing yet. `buf` shorter than
    /// max_payload: TooLarge before any I/O (a packet is never truncated).
    fn recv(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError>;
    fn properties(&self) -> LinkProperties;
    fn close(&mut self) -> Result<(), LinkError>;
}

pub struct LinkProperties {
    pub direction: Direction,   // Bidirectional | WriteOnly
    pub duplex: Duplex,         // Full | Half
    pub delivery: Delivery,     // what a successful write proves
    pub epoch: u32,             // connection generation
}
pub enum Delivery { Acked, Buffered, Unacked }

pub struct WriteError { pub error: LinkError, pub progress: Progress }
pub enum Progress { Exact(usize), AtLeast(usize) }   // AtLeast: more may have arrived

pub enum LinkError {
    Timeout, Disconnected, Busy, Closed, AccessDenied,
    Protocol, TooLarge, Unsupported, Os(i64),
}

pub trait Connector {
    type Link;
    /// A new connection epoch. Each call that succeeds returns a larger epoch.
    fn connect(&mut self, wait: Wait) -> Result<Self::Link, ConnectError>;
}
pub enum ConnectError {
    Timeout, NotFound, Busy, AccessDenied, Unsupported, Os(i64),
    IdentityChanged,   // a device answered, but not the bound one
}

/// Staying with one physical device (PRN32 section 11.1).
pub struct Fingerprint(pub [u8; 32]);   // a keyed or salted hash; Debug hides the bytes
pub trait Identified { fn fingerprint(&self) -> Option<Fingerprint>; }
// also for Box<L: Identified> and PacketStream<P: PacketLink + Identified>
pub struct BoundConnector<C> { .. }     // a Connector over ByteLink + Identified
impl<C> BoundConnector<C> {
    pub fn new(inner: C, bound: Option<Fingerprint>) -> Self;
    pub fn pin_first(inner: C) -> Self;                   // binds to the first device
    pub fn bind(&mut self, bound: Option<Fingerprint>);   // None: take any device
    pub fn seen(&self) -> Option<Fingerprint>;            // of the last link made
}

/// A ByteLink made from a PacketLink: writes are chunked to max_payload,
/// reads drain one received packet at a time (one buffered remainder).
pub struct PacketStream<P: PacketLink> { .. }
impl<P: PacketLink> PacketStream<P> {
    /// Refuses a `Delivery::Unacked` link and hands it back (DIO02 rule 3).
    pub fn new(inner: P) -> Result<Self, LossyTransport<P>>;
    /// The explicit choice to stream over a transport that may lose packets.
    pub fn new_lossy(inner: P) -> Self;
}
pub struct LossyTransport<P>(pub P);      // Debug names the type only

impl<L: ByteLink + ?Sized> ByteLink for Box<L> { .. }
```

`Delivery` meanings: `Acked`, the peer's transport layer acknowledged the bytes;
`Buffered`, the bytes are in a buffer on this side of the wire; `Unacked`, they
were put on the wire and nothing is known. **None of the three means the device
acted on them.**

### Rules

1. A link is one connection epoch. After `Disconnected` it is dead: every later
   call fails. Only the layer that owns job state may ask a `Connector` for a new
   one, and a new epoch never resumes a job.
2. No link retries a write.
3. `Wait::NoWait` makes one non-blocking attempt. `Wait::Until(t)` with `t` not
   after the clock's now returns `Timeout` without touching the device. There is
   no unbounded wait.
4. `read` with an empty buffer returns `Ok(0)`. `read` on a `WriteOnly` link
   returns `Unsupported`; callers check `properties()` first.
5. Callers bound `Ok(0)` loops by deadline **and** poll count.
6. `PacketStream` progress counts whole packets that were sent; a failure during
   a send gives `AtLeast`. A zero-byte packet cannot be told apart from
   "nothing yet" and is ignored.
7. `close` is idempotent and returns `Ok` on a link that is already closed.
   Rule 1's "every later call fails" covers reads, writes, sends and receives,
   not `close`.
8. `PacketStream` buffers at most 64 KiB (`MAX_BUFFERED_PACKET`). A link with a
   larger `max_payload` can be written but reading it is `TooLarge`; a link that
   reports more bytes than the buffer holds is `Protocol`. A disconnect or
   close discards the buffered remainder. A protocol violation (`Protocol`
   from the packet link on send or receive, or a receive longer than the
   buffer) kills the stream: the remainder is discarded and every later read
   and write is `Protocol`. Recovery is a new link. Bytes already in the remainder are
   handed out whatever `wait` says, since the device is not touched.
9. A bound `BoundConnector` accepts only a link whose fingerprint equals the
   bound one; another, or none, is closed (a failing close changes nothing)
   without being read or written, and is `IdentityChanged`; `seen` keeps the
   last accepted device. The inner connector's errors pass through unchanged.
   A device with no fingerprint cannot be bound to: a caller that requires a
   binding must check that `seen` is `Some`. The adapter that opens the device
   does the hashing; the serial number itself never leaves it. The hash must
   be keyed or salted, and its bytes never logged or persisted in plain form.
10. A connector made with `new(inner, None)` accepts device changes. A caller
    that means to stay with one device binds right after the first connect,
    checking that `seen` is `Some`, or uses `pin_first`, which refuses a
    nameless device and binds to the first named one (and again after
    `bind(None)`).

### Reuse

`board-vm` stream traits are byte-at-a-time with no deadlines: adapters
(`ByteLink for BlockingUsbCdc` and the UART equivalent) come later rather than
adopting them. `device-driver-framework`'s `CharacterDevice` (D12) models an
OS device table, is `std`, and reports neither deadlines nor progress; not
reused. `ByteLink` is deliberately that shape plus both.

### Fakes (feature `fake`)

```rust
pub enum LinkOp { Write, Read, Send, Recv, Close, Connect }
pub enum LinkEffect {
    Timeout,
    Partial { accept: usize },      // accept that many, then Timeout
    Disconnect { after: usize },    // accept that many, then permanently Disconnected
    Busy,
    Slow(core::time::Duration),     // advance the SimClock, then behave normally
    ZeroLength,
    Short { max: usize },           // byte read returns at most `max`
    DropPacket,                     // packet link: send reports success, packet vanishes
    DuplicatePacket,                // packet link: peer sees it twice
    Os(i64),
    AccessDenied,
    Protocol,                       // the other end broke the transport's rules
    IdentityChanged,                // connect only: the connector says so
    OtherDevice,                    // connect only: an unannounced swap
    Overclaim,                      // packet recv only: length past the buffer
}
pub struct MemoryLink { .. }        // was MemoryTransport
pub struct MemoryPacketLink { .. }
pub struct MemoryConnector { .. }   // hands out links with increasing epochs
impl MemoryLink {
    pub fn new(clock: SimClock, properties: LinkProperties,
               faults: FaultPlan<LinkOp, LinkEffect>) -> Self;
    pub fn push_incoming(&mut self, bytes: &[u8]);
    pub fn written(&self) -> &[u8];
    pub fn faults(&self) -> &FaultPlan<LinkOp, LinkEffect>;
    pub fn faults_mut(&mut self) -> &mut FaultPlan<LinkOp, LinkEffect>;
    pub fn disconnect(&mut self);   // the device goes away
    pub fn is_open(&self) -> bool;
    pub fn unread(&self) -> usize;
    pub fn set_fingerprint(&mut self, fingerprint: Option<Fingerprint>);
}
impl Identified for MemoryLink { .. }
```

A `Slow` that passes the deadline becomes `Timeout`. A read with no data under
`Wait::Until(t)` advances the clock to `t` and returns `Timeout`; under `NoWait`
it returns `Ok(0)`. `Disconnect` reports `Progress::AtLeast(after)`; `Partial`
reports `Exact(accept)`, both clamped to the bytes offered. `Slow` under
`NoWait` is `Timeout`. `AccessDenied` and `Protocol` move nothing and leave the
link alive (on `connect`, `Protocol` is a no-op). `OtherDevice` hands out a link
whose fingerprint differs from the one it would have had. An effect that does not apply to an operation is a
no-op. Capacity: 32 MiB written; beyond it `TooLarge`; a packet link also keeps
at most 65,536 packets.

### Properties, tests

| ID | Property | Mutant |
|---|---|---|
| DL-P1 | with no faults, written bytes equal the concatenation of writes | drops the last chunk |
| DL-P2 | on a write error, `written()` grew by a prefix of the data at least `progress` long | reports the requested length |
| DL-P3 | after disconnect or close every operation fails | reconnects silently |
| DL-P4 | reads lose no incoming bytes under `Short`/`ZeroLength` | discards the unread tail |
| DL-P5 | no operation succeeds past its deadline | ignores `Slow` |
| DL-P6 | `PacketStream` output equals input for any chunking and any `max_payload >= 1` | loses the remainder |
| DL-P7 | `PacketStream` never sends a packet longer than `max_payload` | off-by-one chunk |
| DL-P8 | connector epochs strictly increase | reuses the epoch |
| DL-P9 | a bound connector yields no link to any other device, and says nothing to it | accepts any device |

E3 uses generated operation sequences plus a reference model. E4: the same
decoded from bytes, with fault plans, for `MemoryLink` and `PacketStream`,
100,000 cases each. Hostile: huge `after`/`accept`, zero buffers, past
deadlines, `max_payload` of 1 and of `usize::MAX` (checked arithmetic, no
allocation of that size). E5: the `PacketStream` chunk arithmetic is a
Warrant/SAT candidate (bounded lengths); the rest `not-yet-provable`
(stateful).

## Divergence from the phase-0 draft

`byte-transport`/`ByteTransport` became `device-link`/`ByteLink`; `PacketLink`,
`Connector`, `LinkProperties` and `PacketStream` are new; the `wall_clock`
deadline became `mono_clock::Wait`; `SimClock` moved to DIO01.
