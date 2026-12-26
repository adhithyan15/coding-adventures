# PRN32 — Shared cores: sans-IO machines, host ports and the effect guard

| Field | Value |
|---|---|
| Crates | `effect-machine`, `host-ports`, `effect-ledger`; reduced: `durable-queue`; reworked: `print-session` |
| Layer | above L4 (`print-session`), below any application |
| Parent | [PRN00](PRN00-composable-print-stack.md). Uses [PRN03](PRN03-printer-dialect.md), [PRN05](PRN05-print-session.md), [PRN12](PRN12-print-discovery.md), [PRN27](PRN27-fake-printers-and-chaos.md), [PRN33](PRN33-device-capabilities.md), DQ00, DQ02, DQ03, IDM00, DIO00, DIO01 |
| Status | See §13 |

Section numbers are stable because crates cite them; gaps in the numbering are
deliberate. Application-level layers are not specified here.

## 1. Purpose and the boundary

Logic that every host needs is written once, in Rust, as sans-IO machines.
A platform owns rendering, gestures and its own words; the shared core exposes
state, events and commands, and reaches the platform only through the ports of
§5.

## 1A. Four layers

| | Layer | Knows | Never knows |
|---|---|---|---|
| 1 | **Publisher** (the application) | what a message means and where it should go | how, when or by which host it is delivered |
| 2 | **Durable pub/sub** (`durable-queue`) | topics, priority, a publish key, an opaque payload, subscriptions, leases, acknowledgements | who publishes, who reads, what a message means, whether anything happened because of it |
| 3 | **Effect guard** (`effect-ledger`) | that a delivered message leads to an effect that cannot be undone; whether it began; what the backend said; what a person decided | what the payload means; priority |
| 4 | **Backends** | one kind of payload and one device or service | other topics, priority, leases, the ledger |

**The queue's guarantee, stated plainly: at least once.** A published message
is delivered to every subscription of its topic until a subscriber
acknowledges it; after a crash or an expired lease it is delivered **again**.
The queue never promises "once", and nothing above or below may assume it.
Turning at-least-once into "at most one physical effect" is layer 3's job.

A backend takes a delivery, never picks one. It prepares without changing
anything, is told to commit only after `Began` is durable, acts at most once
per commit, and reports one outcome within a bounded time; an end that is not
definite is unknown. A probed-capability broadcast and a rules table that
derives the resend policy from it are designed but **not built**.
The rows other sections name:

| Row | The backend | Resend policy |
|---|---|---|
| D1 | a resend makes a new object (paper always does) | never; a person starts a new attempt; doubt blocks the topic |
| D2 | unknown, or facts that contradict each other | as D1 |
| D3 | the same content twice is harmless, confirmed on the real device | the same payload while still current, a bounded number of times |
| D4 | latest wins and the device refuses a lower sequence, both confirmed | bounded idempotent retry; doubt does not block a newer sequence |

## 1C. `durable-queue` reduced; `effect-ledger` extracted

`durable-queue` (DQ02) names no printer or application concept. But it does two jobs: delivery, and
guarding an effect. The design splits it. **The effect code is moved,
with its tests and crash enumeration, not rewritten.**

| `durable-queue` today | Goes to |
|---|---|
| journal (`record-log`), `Open(epoch)`, compaction, space rules, owner tag | stays |
| `submit` with key and fingerprint (`Duplicate`, `Conflict`) | stays, as `publish` |
| lanes, injected ordering (DQ03), `claim_next`, leases, `renew`, `release{hold}`, `unhold`, `max_in_flight` (flow control) | stays; a lane is a topic |
| `cancel`, `reprioritize`, `transfer` | **stay**: see below |
| `begin_effect`, `Started`, `checkpoint`, `settle`, `InDoubt`, `AwaitingConfirmation`, `Confirmation` and its kinds, `resolve` with event keys, `Dead` and `max_attempts`, `OnInDoubt`, `confirm_within`, `awaiting()`, `in_doubt()`; records 6–9; invariants DQ-Q4, Q11, Q12 | **`effect-ledger`** |

`reprioritize` stays because order within a topic is delivery, and changing it
must be one durable record (DQ-Q7). `transfer` and `cancel` stay because
re-addressing or withdrawing an **undelivered** message cannot be built from
publish and acknowledge without a window in which a crash loses or doubles it.
All three refuse a leased message; none says anything about effects.

What the reduced queue must gain:

| | Gap | Closed by |
|---|---|---|
| G1 | **No acknowledgement and no subscriptions.** Its only end states are effect states. | `subscribe(topic, name)`, durable. A message is kept until every subscription that existed at publish has `ack`ed it. Consumers of one subscription compete by lease. States shrink to `Ready` (may be held), `Leased`, `Acked`, `Cancelled`; a lease that ends, and every lease at reopen, returns to `Ready`. |
| G2 | **No "latest wins".** | `Publish.latest`: one record also drops `Ready` messages of that key with a lower sequence, and refuses a lower one than the highest seen. This is compaction by key, an economy only: the guard, not the queue, stops an older effect (I-1). |
| G3 | **One writer, one process**; remote readers are out of scope. | Unchanged in the queue: each queue keeps one writer. A later handoff layer moves a message from one queue to another; a subscriber is a durable name with a credit window. |
| G4 | **It blocks on its medium**, and §6 forbids blocking in a browser tab. | `LogMedium` over `JournalStore`; in the browser the core runs in a worker on a synchronous private file. |
| G5 | **The ordering rule needed**: overdue first, then due within a window, then priority (which may be negative), then arrival. | A DQ03 policy with that rule, with a clock-jump test. |

What `effect-ledger` needs beyond the moved code:

| | Gap | Closed by |
|---|---|---|
| G6 | **Redelivery was impossible; now it is the rule.** A message that arrives again after `Began` must not be acted on. | The ledger is keyed by (message, attempt). A delivery whose attempt has `Began` and no `Ended` is in doubt; one already ended is acknowledged and dropped. |
| G7 | **Outcomes stayed inside the queue.** Nobody else could learn them. | The guard publishes `Ended` and `Resolved` to a reply topic, each under a key, so a repeat is harmless. |
| G8 | **Nothing records the policy, or who asked for a retry.** | `Began` carries the policy `rev`; `Resolved::Retry` carries its source (person or policy). |
| G9 | **No importer** for a journal written by an earlier engine. | A one-time import: every unsettled job is published under its old key; one that had started gets `Began` with no end, so it arrives in doubt. Not built. |
| G10 | **Named tests missing**: priority jumps (I-2), death while printing becomes in doubt on restart, refusal at print time requeues, every problem holds then prints once, and a seeded simulation with mutants. | `G::` tests over queue, ledger and fakes. Not built. |

**Three timers, and dead letters.** They are different things and are never
merged into one "TTL".

| | Set by | Measured on | When it passes |
|---|---|---|---|
| **Lease** (visibility timeout) | the subscriber, at `claim_next`; renewable | monotonic clocks: the queue's for redelivery, the subscriber's own for "do I still hold it" | the message is `Ready` again and is **redelivered**. This is safe only because of what receives it: a handoff layer (not built) dedupes by message id, and the guard treats a message whose effect began as in doubt (I-1) |
| **Expiry** (deliver-by) | the publisher, `Publish.expires` | the wall clock of the host that holds the queue (for the authoritative queue, the server), never a subscriber's; with no wall clock nothing expires | the message is never delivered again: it moves to the topic's **dead-letter topic** with its reason. A message leased at that moment stays with its holder, who may still `ack` it; it is not redelivered |
| **Delivery attempts** | the topic's configuration: a maximum, and a backoff between attempts | counted per lease that ended without `ack` or a clean `release` | dead letters, reason `too_many_attempts`: one poison message cannot spin or starve its topic |

Nothing is dropped silently: a dead letter keeps its payload, key, attempt
count, reason and time, is listed for a person, and leaves only by a person's
`replay` (a **new publish**, new key, recorded with the old id) or `discard`.
Dead-lettering stops delivery and nothing else. A signed "valid until" inside a
payload is not the queue's: the backend and the publisher check it again, so a
host with a lying clock still cannot act on a stale payload.

| | Gap | Closed by |
|---|---|---|
| G11 | `deadline` only orders; nothing expires. | `Publish.expires`, an `Expire` record, checked in `maintain` and at `claim_next`. |
| G12 | No dead-letter topic; `Dead` was an effect state. | One per topic: `dead(topic)`, `replay`, `discard`, each one record. |
| G13 | Attempts were counted at `begin_effect`; there is no backoff; a lease is one global setting. | A delivery count per message, `not_before` after a failed attempt, and a lease length per `claim_next`. |
| G14 | **No per-key exclusivity.** With several consumers on one topic, two messages for the same thing can be out at once and finish in either order. | Message groups, as in FIFO queues: at most one message per `latest` key is leased or owned-without-outcome at a time; `claim_next` skips the rest of that key and takes the next eligible message. A fencing token per lease. Both land in **Phase 4a**, in the queue; A later phase tests them across devices. |

| Test (each: inject, handling, recovery) | Says |
|---|---|
| `Q::a_lease_that_expires_mid_work_redelivers` | redelivered once the lease ends, never before; with a guard on top, see I-1 |
| `Q::a_lost_renewal_is_a_stale_lease_not_a_second_holder` | the late `ack` is refused as stale and changes nothing; the new holder finishes |
| `Q::a_message_that_expires_while_leased_is_settled_by_its_holder` | `ack` accepted; without it, dead letters; never redelivered |
| `Q::expiry_follows_the_queue_hosts_clock` | subscriber clocks skewed both ways; wall clock absent, jumping back and forward |
| `Q::a_poison_message_goes_to_dead_letters_and_the_topic_moves_on` | crash at every record; the count survives reopen and compaction |
| `Q::a_replayed_dead_letter_is_a_new_publish` | delivered once more under a new key; a repeated `replay` is a duplicate |
| `G::a_stale_signed_payload_is_refused_above_the_queue` | queue clock wrong: the backend's check still refuses |

Already covered, so not gaps: holds, fail-stop after a failed append (a
poisoned queue), torn tails, corruption refusing to open, crash at every
append, journal growth and compaction, cancel of waiting work only.

## 2. Invariants

### I-1 AT MOST ONE EFFECT PER ATTEMPT

The queue delivers at least once. For one attempt of one message, on any
backend and any host:

1. at most one host ever commits it;
2. a backend acts at most once per `Commit`, so **at most one physical object
   exists per attempt**;
3. after `Commit`, an end that is not definite is **in doubt**, and nothing is
   sent again unless the policy it was committed under allows a resend (D3,
   D4), the payload is identical, and it is **still current** (no higher sequence for its key, not past its deadline, not cancelled). Otherwise only
   a person resolves it, and `Retry` is a new, numbered attempt.

"Print at most once" is this with row D1.

**The ledger.** Three records per attempt, each durable before what it permits:

```text
 Began{message, attempt, policy_rev, within}     before Commit; `within` bounds the backend's answer
 Ended{message, attempt, Confirmed | Sent | Failed | NotStarted | Unknown}
 Resolved{message, attempt, Confirm(kind) | Retry | Abandon, by}    a person, or policy (D3, D4)

 delivered ──Began──► began ──Ended: Confirmed──────────────► done ── ack
     ▲                  │ ├─Ended: Sent──► awaiting ──Resolved: Confirm──► done ── ack
     │ NotStarted,      │ └─Ended: Unknown, or delivered again, or `within` passed
     │ Failed{retry}    ▼
     └──────────────  in doubt ──Resolved: Confirm / Abandon──► ack
     └── Resolved: Retry (attempt + 1) ──┘      (parked meanwhile: release{hold})
```

**Within a host.** A crash between `Began` and `Ended` replays as in doubt. A
message delivered again is looked up first (G6). A doubt under D1 or D2 blocks
its topic: the guard claims nothing more from it until a person answers.

| Test | Says |
|---|---|
| `G::a_redelivered_message_is_never_committed_twice` | every lease expiry, crash and reopen of the queue between any two steps; the fake's ground truth never holds two objects for one attempt |
| `G::a_failure_after_commit_is_in_doubt_and_blocks_the_topic` | every post-line fault of §9 |
| `G::a_crash_between_began_and_ended_replays_as_in_doubt` | journal cut at every record boundary (DQ-Q4, moved) |
| `G::a_new_attempt_is_started_only_by_a_person` | no automatic path reaches `Retry` under D1 or D2 |
| `G::a_resend_needs_the_policy_the_same_payload_and_still_current` | D3, D4; superseded, overdue or cancelled in between: no resend |
| `G::done_always_has_a_confirmation` | DQ-Q11, Q12, moved |
| `print::no_chunk_is_ever_written_twice` | in the printing backend: the fake link's byte log never repeats a job chunk |

### I-2 Priority lives only in the queue

A high-priority message published later is delivered before those already
waiting on its topic. Neither the guard nor any backend knows why. Topics are
independent: a full, held or blocked topic never delays another. A committed
delivery is never overtaken. No item named `priority`, `lease`, `journal` or
`deadline` belongs in a backend crate, `print-session`, `printer-dialect`,
`device-link` or `host-ports`.

## 5. The host interface: six ports

A new platform implements these and nothing else. Each is a blocking Rust trait
in `host-ports`, bounded by `mono_clock::Wait`, **and** has an effect twin (§6)
with the same fields, for hosts that cannot block. A conformance suite
(`host_ports::conformance::<port>`) runs against every real adapter and against
the fake, so a fake cannot drift from what hosts do.

```rust
// 1. Bytes to the printer. Exists in device-link; unchanged.
pub trait ByteLink {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError>;
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError>;
    fn properties(&self) -> LinkProperties;
    fn close(&mut self) -> Result<(), LinkError>;
}
pub trait Connector { type Link; fn connect(&mut self, wait: Wait) -> Result<Self::Link, ConnectError>; }

// 2. HTTP. One request, one bounded response. No redirects, no cookies, no cache.
pub struct HttpRequest { pub method: Method, pub url: String, pub headers: Vec<(String, String)>,
                         pub body: Vec<u8>, pub max_response: usize }
pub struct HttpResponse { pub status: u16, pub retry_after_s: Option<u32>, pub body: Vec<u8> }
pub enum HttpError { Offline, Dns, Refused, Tls, Timeout, TooLarge, Cancelled, Os(i64) }
pub trait HttpTransport {
    fn send(&mut self, request: &HttpRequest, wait: Wait) -> Result<HttpResponse, HttpError>;
}

// 3. Secrets: a service token, a key seed. A slot is a fixed name, never a path.
pub enum Slot { PairedServer, DeviceKey, LanClient }
pub enum SecretError { Locked, Denied, Corrupt, Full, Os(i64) }
pub trait SecretStore {
    fn load(&mut self, slot: Slot) -> Result<Option<Secret>, SecretError>;
    fn save(&mut self, slot: Slot, value: &Secret) -> Result<(), SecretError>;
    fn delete(&mut self, slot: Slot) -> Result<(), SecretError>;
}

// 4. An append-only durable log, with a typed error.
pub enum JournalError { Full, Denied, Corrupt, Os(i64) }
pub trait JournalStore {
    fn load(&mut self) -> Result<Vec<u8>, JournalError>;
    fn append(&mut self, bytes: &[u8]) -> Result<(), JournalError>;   // durable before Ok
    fn replace(&mut self, bytes: &[u8]) -> Result<(), JournalError>;  // old or new, never half
    fn truncate(&mut self, len: usize) -> Result<(), JournalError>;
}

// 5. Time and randomness.
pub trait Clock { fn now(&self) -> Ticks; }                    // mono-clock; never goes back
pub trait Pacer { fn pause(&mut self, d: Duration); }          // blocking hosts only
pub trait WallClock { fn unix_seconds(&self) -> Option<u64>; } // None: not set yet
pub trait Entropy { fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError>; }

// 6. Facts. No serial numbers shown; no decisions.
pub struct UsbFacts { .. }       // defined in host-ports: a port never depends on a driver
pub trait HardwareFacts {
    fn device(&mut self) -> Result<device_capabilities::DeviceFacts, FactsError>;
    fn usb(&mut self) -> Result<Vec<UsbFacts>, FactsError>;
}
```

**Where the paired-server token may go.** The shared core, not the host, decides
this. It attaches the `PairedServer` token only to a URL whose scheme is `https`
and whose host and port are exactly those of the paired server; it refuses a URL
with user information, and there are no redirects. Every other request goes
without it. The only cleartext exception is the named mode `LanCleartext`, for a
box on a `DirectCable` or `LocalNetwork` bearer
([DIO07](DIO07-edge-uplinks.md)). It uses DIO07's narrow LAN client credential,
kept in its own slot (`Slot::LanClient`), never the paired-server token; the API
token itself never travels in cleartext. The core sends it only to the exact
host and port recorded when a person paired that box in this mode, and follows
no redirects. The mode is never enabled automatically, and never as a fallback
after an `https` failure. A PRN24 print credential is separate again. A test offers `http`, another host,
another port and a look-alike host, and checks that no token is sent. For
`LanClient` it also offers another host or port than the paired one, a redirect,
a box never paired in this mode and a failing `https` request, and checks that
nothing is sent and the mode does not turn on.

`Secret` has a hidden `Debug` and one `expose()`. `UsbFacts` has no field for
the serial number string, but a device's own strings may still contain it and
may be hostile. So the names are `BoundedText` (bounded, no control or direction
characters, not shown by `Debug`), the IEEE 1284 device ID is a `DeviceIdBytes`
and the status reply a `StatusBytes` (both bounded and hidden from `Debug`).
`shown_name()` and `shown_manufacturer()` return nothing for a name that may
identify the unit, by the device-identity check (DIO06), with or without a
device ID, and neither is returned when the two read as one would be withheld.
`Debug` of an HTTP request shows `scheme://host[:port]` at most, with `<host>`
for a host name that the check would withhold or that spells a MAC address
(after DIO06's folding; half a MAC is not recognised),
and for an IPv6 address built from one (link-local); other IP addresses stay.
A port that is not a `u16` makes the URL unshown.
`expose_with_serial()` is the one escape hatch to raw bytes,
for drivers that parse them. `Debug` of port calls and results shows written,
read and journal bytes only as counts.

**Deadlines.** A port request is a timed effect (section 6): an expired one is
never performed and a late result reaches the machine as in doubt.
Logging is not a port: the core emits `Event::Diagnostic` without secrets, and
a host prints it or not. Camera pixels are not a port.

**Fault sets** (each fake takes a `fault-plan` script; every row is inject,
assert handling, assert recovery):

| Port | Faults its fake injects |
|---|---|
| `ByteLink` | every `LinkError`; short write with `Progress::Exact`/`AtLeast`; read of 0; garbage, truncated, duplicated, reordered, late and endless replies; unplug before/at/after any byte; re-enumeration under a new epoch |
| `Connector` | every `ConnectError`; a different device answering (identity changed) |
| `HttpTransport` | every `HttpError`; any status; truncated, oversized and non-JSON bodies; reply lost after the server acted; duplicate delivery; slow past the deadline |
| `SecretStore` | every `SecretError`; value lost (reinstall); save acknowledged but not kept |
| `JournalStore` | every `JournalError`; torn tail; crash between any two records; `replace` failing half way; a log from a newer version |
| `Clock`/`WallClock`/`Entropy` | clock stalls; wall clock unset, wrong, stepping backwards; entropy unavailable |
| `HardwareFacts` | permission not yet given; a device vanishing between two reads; malformed descriptors (already fuzzed in `usb-wire`); a failed authenticator, network or form-factor probe, which must give `Unknown`, never `Absent` or a guessed value ([PRN33](PRN33-device-capabilities.md)) |

## 6. The execution model: sans-IO machines

Hosts differ: some can block on a thread, while a browser's promises may not
block at all. **Decision: every core crate is
a sans-IO state machine.** It never blocks, sleeps, reads a clock or calls a
port. Time arrives with each input.

```rust
// effect-machine
pub trait Machine {
    type Input; type Effect; type Event;
    fn handle(&mut self, input: Self::Input, now: Ticks, out: &mut Outbox<Self::Effect, Self::Event>);
    fn lapsed(lapsed: Lapsed<Self::Input>) -> Self::Input;   // Effect: Timed; NotStarted | InDoubt | Abandoned | Cancelled | CommandLost
}
pub struct EffectId(pub u64);
// Outbox::effect(e) -> EffectId      Outbox::event(e)      Outbox::wake_at(ticks)
// Outbox::cancel(id) -> bool       Outbox::recover()
```

A machine asks for work with an effect (`Write{bytes, deadline}`,
`Read{max, deadline}`, `Http{request, deadline}`, `Append{bytes}` …) and gets
the result later as an input (`Done(EffectId, result)`). Every effect has a
deadline, and `wake_at` guarantees a timer input, so nothing waits forever.

Why this one:

* It is the only model that runs unchanged in a browser tab, on a thread and on
  bare metal. Async Rust needs an executor on every host; blocking traits cannot
  run on a browser's main thread.
* The fault matrix is tested once: a test is a list of inputs and the expected
  effects, with no threads and no time. The seeded simulation replays exactly.
* The repo already has this shape: `mosaic-app-capi` protocol 2
  (`dispatch` / `complete_effect`).

**Two drivers, both tiny:**

* `effect_machine::run_blocking(machine, ports)` executes each effect against
  the §5 traits on the calling thread: native services, tests, and any port
  a native host binds in Rust.
* A C ABI (not built): the shell performs effects and reports each completion:
  every port in wasm, and shell-bound ports (platform HTTP and key stores)
  elsewhere.

A host chooses per port: **Rust-bound** (an FFI crate implements the trait; the composing program runs it on one worker thread it owns) or **shell-bound**
(the effect goes out through the ABI). The machine cannot tell the difference.

**`print-session` reconciled.** Its job logic moves into `SessionMachine`
(inputs `Wrote`, `ReadDone`, `Timer`; effects `Write`, `Read`). The existing
`Session<D, L, C, P, V>` stays, as `SessionMachine` + `run_blocking`, so its API
and its tests (`faults.rs`, `properties.rs`, `protocol.rs`, `sim.rs`) pass
unchanged; that is the gate for the rework. `pacer.pause` becomes `wake_at`.

## 6A. Control state is a definition, not a `match`

The repository has a state-machine library (`state-machine`, spec F01; State
Machine Markup, spec F07; `state-machine-source-compiler`; ports in
TypeScript and five other languages). **Every control state machine in this
spec is a State Machine Markup definition (`<crate>/machines/<name>.states.toml`),
compiled at build time to static Rust tables.** No hand-written transition
`match` holds control logic.

| Machine | Crate | States, in short |
|---|---|---|
| message lifecycle | `durable-queue` | ready (held), leased, acked, cancelled, dead-lettered (expired, too many attempts) |
| effect lifecycle | `effect-ledger` | delivered, began, awaiting, in doubt, done, abandoned (§2 I-1) |
| job | `print-session` | idle, pre-flight, ready to send, sending, awaiting report, printed, sent, failed, in doubt |

**Division of labour.**

* The **definition** holds control states, events, named guards and effect
  names, and nothing else.
* **Extended data** (fencing tokens, attempt numbers, keys, deadlines, policy)
  lives in a typed struct beside it. A **guard** is a plain function
  `fn(&Data, &Input) -> bool` registered under its name; an **effect** is a
  plain function `fn(&mut Data, &Input, &mut Outbox)` under its name. Effect
  names carry no parameters: the function reads them from the data and input.
* **`effect-machine` drives the compiled table directly.** It gains one
  generic type, `TableMachine<Table, Data>`, that implements `Machine`: map the
  input to an event, take the first transition whose guard holds, run its
  effects into the `Outbox`. A crate supplies its table, data, guards and
  effects, and writes no `handle`. There is one transition mechanism; a machine
  that still implements `Machine::handle` by hand is counted by
  `ARCH::no_hand_written_transitions`, a shrink-only ratchet that reaches zero
  when every machine is converted.

**What the transducer lacks for this.** `state_machine::transducer` was built
for tokenizers. Each addition goes into `state-machine` itself, with F01 and
F07 amended first and its own tests; no fork, and the other language ports
follow the same vectors.

| | Gap | Addition |
|---|---|---|
| T1 | **Guards are declared but never evaluated**: `process` picks the first transition by state and input alone. | Evaluate the transition's named guard through a caller-supplied resolver; an unknown guard name is an error at build, not at run. |
| T2 | **`std`, strings and allocation on every step** (`HashSet<String>`, cloned names, an error `String`). The core is `no_std + alloc`. | A table runtime: states, events, guards and effects as generated enums; transitions as a `&'static` slice; a typed error. `state-machine-source-compiler` emits it instead of a constructor that rebuilds the definition at run time. |
| T3 | **The trace grows without bound**: every step is pushed to a `Vec`. | Off by default; a bounded ring for tests. |
| T4 | **A missing transition is only a runtime error.** | A `refuse` entry per (state, event), and a checker (below). |
| T5 | **No analysis for transducers** (reachability and Graphviz export exist for DFA and NFA only). | Reachability, dead-state and exhaustiveness checks, and diagram export, for transducers. |
| T6 | **No way to resume**: a durable machine restarts from a journal. | `set_current_state` exists; the table runtime keeps it, typed, and replay never runs guards or effects. |

Fine as they are: it already consumes named events (not only characters);
`consume`, `$any` and `$end` are simply unused; effect parameters are not
needed (above).

**Gates, for every definition, run from the owning package's `BUILD`:**

1. **Exhaustive**: every (state, event) pair has a transition or an explicit
   `refuse`. Where guards split a pair, the last transition is unguarded.
2. **Reachable**: every state can be reached from the initial one, and every
   non-terminal state can reach a terminal one.
3. **Closed**: every guard and effect name has exactly one registered function,
   and every registered function is used; this is a compile error (the names
   are enum variants), so an unknown effect can never be skipped at run time.
4. **Drawn**: a diagram generated from the definition is embedded in the
   crate's README, with a drift test.
5. **One definition, two runtimes**: a TypeScript host reads the same
   definitions as `.states.json` through the TypeScript `state-machine`, with
   the same guard and effect names. A shared vector file (state, event, guard
   answers → next state, effect names), generated by walking each table, must
   pass in both runtimes.

## 9. The fault matrix

Faults are tested once, in the shared cores, with the fakes of §5: each row is
inject, assert handling, assert recovery. Per host, only the port adapters are
tested, through `host_ports::conformance` plus the faults only that operating
system can produce (a device node replaced, a claim refused, a stalled pipe, a
revoked permission, a locked key store, a full storage quota).

### 11.1 `print-session`: timing and tolerance rules

Each rule has a test in `print-session`, listed in its README under "Behaviour
decisions". "Preset" is `SessionConfig::brother_ql()`.

| Behaviour | Rule |
|---|---|
| Drain before status | until 100 ms quiet, at most 1 s |
| Status query | preset: 3 attempts of 1 s |
| Stale "completed" heard before sending | counted only after "printing", declared by the dialect (`completion_needs_busy`) |
| Job time limit | 30 s + 10 s per further page; cooling extension kept, off in the preset |
| Tail wait after the last page | 500 ms, errors forgiven |
| Read errors | up to 4 failed reads in a row tolerated |
| Damaged replies (not in the first table) | resynchronise on the next header; junk and then no report is `BadStatus` |
| Bytes accepted, no report possible | `Sent` |
| Dry run and per-chunk validator | always |
| "May still be printing" after doubt | listen only until heard to stop |
| Printer identity binding (hashed serial) | `device-link`'s `BoundConnector` |
| Dialect | generic |

## 13. As built

### Phase 1: `effect-machine` and `host-ports`

Built in `code/packages/rust/`. Where this differs from, or fills in, the text above:

* **Two `run_blocking`s.** `effect-machine` is below `host-ports`, so
  `effect_machine::run_blocking` takes a `Driver` trait (now, perform, wait,
  event), an `Outbox` and a **step budget**, so a stalled clock cannot hang a
  host. `host_ports::effect::run_blocking` runs a machine against the six ports.
* **A step commits when `handle` returns.** `run_blocking` takes
  `first: &mut Option<Input>`. Its memory between calls is a phase (idle,
  performing an id, or handling with the last id issued before and the
  source of the input), the owed reports (ids only), and the counts
  `accepted` and `torn`. On entry, without calling anybody: an unwound
  `perform` becomes `InDoubt`; a torn step counts, its queued effects become
  `Abandoned`, a torn result becomes `InDoubt` (it goes to a person), a torn
  report is given again and a torn timer is owed again. Each turn delivers
  events, picks one input (owed report, then `first`, then timer, expiry,
  effect or wait), hands it over and commits.
* **Turns and early timers.** A due wake-up goes ahead of a waiting effect,
  but never twice in a row. A wait that returns early keeps the wake-up.
* **No automatic retry.** The driver performs each effect at most once and
  never re-asks an abandoned or doubted one (I-1).
* **Invariants of `effect-machine`** (each tested with a defect switched on
  by a `cfg(test)` switch that no feature or dependent's build can reach (a
  gate test checks it), and by a sweep that makes the Nth, and
  the Nth and Mth, call into the machine or driver panic): EM-P1 ids increase
  and effects are first in, first out; EM-P2 performed at most once; EM-P3
  work bounded by the step budget; EM-P4 due timers and effects take turns;
  EM-P5 a wake-up is not forgotten before its instant; EM-P6 `TableMachine`
  handles every state, event and guard answer; EM-P7 every issued id gets one
  committed report (result, `NotStarted`, `InDoubt`, `Abandoned`,
  `Cancelled`); EM-P8 the
  commit is field writes only; EM-P9 only effects of committed steps are
  performed; EM-P10 a torn step's effects are `Abandoned`; EM-P11
  `NotStarted`, `Abandoned` and `Cancelled` mean never performed, and nothing is performed
  at or after its deadline; EM-P12 `first` is untouched (`Some`), accepted
  (`accepted` up by one) or torn (`None`, `torn` up); EM-P13 owed reports and
  waiting events go before `first`; EM-P14 events leave only after the sink
  returns; EM-P15 a wake-up is cleared only as its timer is handed to a step;
  EM-P16 exactly what a committed step cancelled is `Cancelled`;
  EM-P17 after a torn step no previously queued effect is performed until the
  machine has reacted.
* **Cancel.** A step may cancel queued effects (`Outbox::cancel`), so the rest
  of a job in doubt is not sent. It applies at commit; a torn step cancels
  nothing, so a torn timer step is given a timer again and a torn command
  (not replayed) is reported `Lapsed::CommandLost`, both ahead of any effect.
  `Outbox::recover` lets a caller cancel by hand after an unwind. The torn
  timer goes ahead of owed reports too. A machine changes its own state only
  after queuing and cancelling; `TableMachine` moves its state only after every
  effect function has returned. Driven by hand, a `TableMachine` withdraws what
  a torn call queued (`Abandoned`) before it handles again.
* **Deadlines are enforced by the driver.** `Machine::Effect` implements
  `Timed { deadline() -> Ticks }` and `Machine` requires
  `lapsed(Lapsed<Input>) -> Input` (`TableData` likewise). A shell driver must
  give the same guarantees itself (deadlines, the in-doubt report and torn-step
  handling): `next_effect` and `take_effects` give none.
* **The outbox is memory.** A process crash, abort or power cut loses it: that
  needs the durable `Began`/`Ended` ledger of I-1, a restored "sending" state
  mapped to in doubt, and `Outbox::starting_after`.
* **Deadlines.** Every effect is a `PortRequest { call, deadline }`. The
  secret, journal, randomness and fact traits of §5 take no `Wait`, so the
  blocking driver ignores the deadline for them; a shell should honour it.
  A timer is `wake_at`, not an effect.
* **`Clock` and `Pacer`** are `mono-clock`'s traits, re-exported.
* **Not specified, chosen:** `Method` is `Get` or `Post`; `FactsError` is
  `PermissionNeeded`, `Unavailable`, `Malformed` or `Os`; `truncate` at or past
  the end changes nothing; `Debug` of HTTP requests, responses and random bytes
  hides their contents; one `PortCall::CloseLink`, and `Connect` closes any
  open link first.
* **Hardened later:** `UsbFacts` and `Interface` moved from `printer-probe`
  into `host-ports` (`printer-probe` re-exports them); `conformance::byte_link` takes a `Peer` (the device's end)
  and moves bytes both ways; every rule in `conformance::RULES` has a negative
  control.
* **Fakes and suites** are behind features `fake` and `conformance`. Reply
  faults wrap `device-link`'s `MemoryLink` (`FakeLink`); `device-link` itself is
  unchanged. The HTTP suite needs a server offering the paths documented on
  `conformance::http`. The suites have run against the fakes only: no real
  adapter exists yet.
* **Connector identity:** `Connector` has no identity method and needs none.
  `device-link`'s `BoundConnector` wraps any `Connector` whose links implement
  `Identified`, and answers another or a nameless device with
  `ConnectError::IdentityChanged` (§11.1, DIO00 rule 9). The `device-link` fake
  injects that error, and an unannounced swap (`LinkEffect::OtherDevice`).
* **`mosaic-app-runtime`: not used.** Its trait is a UI view-model protocol
  (props, render revisions, UI events, colour scheme), needs `std` and
  `serde_json`, and passes no time in. Only its JSON-safe effect id limit
  (2^53 − 1) is copied.

### Phase 3: `print-session` sans-IO

`SessionCore` and `SessionMachine` (`effect_machine::Machine`) emit
`host_ports::effect::PortRequest` (`Write` and `Read` only) and timers; the
blocking `Session` keeps its API and drives the same machine, so every earlier
test passes unchanged.

Where this differs from, or fills in, the text above:

* **Commands, not only completions.** The machine's inputs are `Connect`,
  `Status`, `Start`, `Step` and `Print` (which steps itself) besides `Done` and
  `Timer`. A blocking host lends the job per step, so the core takes it as an
  argument; `SessionMachine` owns one.
* **Two configurations.** The existing test `what_each_reply_fault_means`
  expects one silent status query to be `Unreachable`, so the default keeps one
  5 s query (and cooling extensions). The 3 × 1 s, 4 KiB chunks and no
  extension are `SessionConfig::brother_ql()`. Hosts with a QL use the preset.
* **Strict on purpose:** a duplicated "completed" is `InDoubt`, since it cannot
  be told from a second label; after it, and after an endless stream of
  notifications with every byte sent, the session listens before writing again.
  `status` sends nothing while a job is unresolved. A failure the printer
  reported after bytes had gone stays `Failed { effect_started: true }` and
  needs acknowledgement; **the guard above must treat it as in doubt**. Each
  page waits for its report before the next is sent.
* **Elsewhere:** `StreamDialect::completion_needs_busy`; the QL dialect drops a
  cut-off reply at the next header; `ConnectError::IdentityChanged`.
* **A read effect's deadline** is one poll pause ahead, not "now": a link
  handed an expired deadline does not look.
* **Later:** `may_be_printing` / `assume_printing` carry the busy rule
  across sessions, as a device-node adapter does across opens. Nothing has run on a real
  printer.

### Phase 4s: `state-machine` tables and `TableMachine`

Built: `state_machine::table` (`no_std`), `state_machine::analysis`, the
`control/v1` profile (F01, F07) in both readers and writers, table generation
in `state-machine-source-compiler`, `effect_machine::TableMachine` with
`TableData`, and `src/table.ts` in the TypeScript package.

Where this differs from, or fills in, the text above:

* **T1 is in the table runtime only.** `EffectfulStateMachine` still never
  evaluates guards; it now refuses a `control/v1` definition.
* **T3:** `EffectfulStateMachine` keeps its unbounded trace unless
  `set_trace_limit` is called (existing behaviour). Tables keep none by default.
* **`no_std`** is a default feature `std` on `state-machine`.
* **`TableData`** adds `arrived(input, now)`, so guards and effects can see the
  time, and a required `rejected` for a step the table did not take.
* **Refusals** are a new `refusals` field and `[[refusals]]` section.
* **Generated tables** are used through a committed file and a drift test
  (`state-machine-source-compiler/tests/control_table_test.rs`, the pattern to
  copy), not a `build.rs`.
* **Shared vectors** are in `state-machine-source-compiler/tests/fixtures/`.
  A change there does not by itself rebuild the TypeScript test package.
* **The effect certificate** of `effect-machine` was re-emitted. It reads
  entry points from `src/lib.rs` only, so `TableMachine` lives there and its
  public functions are listed.

#### Phase 4s: remaining

Done: T1 to T6 and the five checks with negative controls. Left: READMEs of
`state-machine` and `state-machine-source-compiler`, and the F09 spec, do not
yet describe the table output; confirm a `--no-default-features` build of
`state-machine` in its `BUILD`.

### As built, Phase 4a

**Done.** DQ02 revision 2. `effect-ledger` holds the moved effect code and its
whole crash enumeration (45 tests, 2 doc). `durable-queue` is publish/subscribe
with fencing, G1, G2, G11, G12, G13, G14; G5 is `DueWindow` in
`schedule-policy`; G6 and G8 are in the ledger.
`ARCH::the_queue_only_delivers` with a negative control. Tests and clippy
`-D warnings` pass for the five crates; no red tests.

**Departures.**
- A lapsed lease is stale even if nobody else claimed it.
- G14 "until done" is a topic setting, `KeyRelease::OnComplete`, and `complete`.
- A held delivery reads as `Empty`, not `NoneEligible` (DQ02 to be aligned).
- No unsubscribe. Messages with no subscriber wait for the first.
- Version 1 queue logs are refused.
- The ARCH check does not forbid `item` or `store` (generic words of
  `schedule-policy` and `record-log`), allows `MediumEffect` and `StoreEffect`,
  and skips fakes and tests. It does not check string literals.
- Give-back after `Owned` is deferred to 4e.

**Phase 4a: remaining.** The revision 2 suites are rewritten: `durable-queue`
has 80 tests and 1 doc test (was 57 and 2), with a reference model, a mutant
for each of DQ-Q1 to Q3, Q5 to Q10 and Q13 to Q16, crash enumeration over a
script reaching expiry, dead letters, replay and `complete`, fuzz, exhaustive,
hostile and store-fault suites. DQ02 and the README match. Left:
- DQ-Q1's mutant is the unsynced medium; DQ-Q6 is sampled and the fault matrix
  flips bits exhaustively.
