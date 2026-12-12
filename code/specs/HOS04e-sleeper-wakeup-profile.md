# HOS04e — Detached process sleeper/wakeup profile v1

## Status and provenance

This is the first public HOS04e contract. It defines a small profile policy
composed from the profile-neutral HOS04a process table and the explicit-time
HOS04d virtual deadline queue. Its compact shared examples are in
`code/specs/fixtures/sleeper-wakeup-v1/cases.json`. The HOS04d v2 queue is
currently a separately reviewed local prerequisite; this document specifies
the dependency and does not claim that prerequisite is already part of this
public tree.

## Purpose and boundary

The profile demonstrates one bounded policy: a runnable process can sleep for
a positive number of virtual-time units, then become ready when its deadline
expires. The profile owns the association between a blocked process and its
sleep timer. HOS04a continues to own process records, and HOS04d continues to
own timer ordering and explicit virtual time.

This is not a scheduler. It does not choose which ready process runs, model
CPU service, create or exit processes, reap records, deliver interrupts, or
make host calls. It does not use wall-clock time. HOS03 logical transition
ticks count machine transitions; they are not elapsed time and never advance
the HOS04d clock. This profile is a detached pure reducer, not an HOS03
Machine integration or a claim of guest-kernel execution.

## Optional HOS03 machine verification

The external Python fixture adapter may run the same HOS04e cases through the
published HOS03 `Machine` as build-time composition evidence. This does not add
an HOS03 import or dependency to the HOS04e runtime package. The adapter's
profile has ID `process-sleeper-wakeup-v1` and stores the complete HOS04e
profile snapshot as its opaque Machine state. It receives a Machine stimulus
with kind `sleeper.request` and exactly one data field, `operation`, containing
the original HOS04e request. It reconstructs the detached HOS04e profile from
that state, applies the operation, and returns the resulting HOS04e snapshot.

For a successful HOS04e operation, the adapter maps each ordered HOS04e effect
to an HOS03 effect with the same kind and fields. For an expected HOS04e
rejection, it returns the unchanged HOS04e snapshot and one
`sleeper.rejected` effect with the stable error code and `unchanged: true`.
This is an explicit adapter projection: the Machine consumes that valid
stimulus, increments its logical tick, records it in Machine history, and
emits the rejection event, while HOS04e component state and successful-request
history remain unchanged. A malformed outer Machine stimulus is rejected by
`Machine.inject` before it enters the pending queue. An unexpected exception
from the HOS04e transition is allowed to escape; HOS03 then leaves the Machine
tick, state, history, events, and pending request unchanged.

The adapter verifies the four canonical HOS04e cases and their 17 operations;
it does not assert compatibility with unavailable historical fixture bytes or
older operation counts. It also restores a real HOS03 snapshot after two
operations of the explicit-time continuation case, when a sleeper timer and
three Machine requests remain pending, then compares the continued events and
final snapshot. The HOS03 tick counts Machine transitions only. HOS04d `now`
changes only when an explicit `clock.advance` request is applied. Invalid
HOS04e profile snapshots remain covered by the HOS04e fixture adapter rather
than being treated as valid HOS03 initial state.

The profile exposes only `process.sleep` and `clock.advance`. The initial
process table and timer queue are supplied as snapshots when constructing the
profile. Existing blocked processes may be unassociated with this profile;
they remain blocked unless an active sleeper timer names them. The profile
never accepts arbitrary process state changes, timer cancellation, process
creation, process exit, or reset, so it has no implicit cleanup or lifecycle
policy.

## Numeric and JSON boundary

All IDs, delays, deadlines, and absolute times use the HOS04a/HOS04d
interoperable safe-integer range `0..=9,007,199,254,740,991`; process and
timer IDs are positive, delays are positive, and absolute times are
nonnegative. Booleans and numeric strings are not integers. Exact integral
JSON spellings such as `2`, `2.0`, and `2e0` denote the same integer. A
fractional, non-finite, or out-of-range token in one of these fields is
`E_INVALID_REQUEST`; validation must not round a fractional value into an
accepted integer. The profile does not introduce a second JSON numeric model.

Payloads and the complete composed snapshot/effect use the HOS03 finite JSON
boundary: nesting depth at most 64, at most 100,000 nodes, and at most
1,000,000 UTF-16 code units per string or key. HOS04a and HOS04d apply their
own component validation as well. A composed successful result must fit its
bounds before any live component or profile history changes. If the two
individually valid constructor snapshots make an oversized initial profile
envelope, construction fails with `E_LIMIT_EXCEEDED` before exposing a profile.
An oversized serialized profile snapshot is rejected by restore with
`E_INVALID_SNAPSHOT`.

## Component state and cross-component invariant

The profile snapshot has exactly this envelope and these field names:

```json
{
  "version": 1,
  "profile": "process-sleeper-wakeup-v1",
  "initial": {
    "processTable": {"...": "exact HOS04a snapshot"},
    "timerQueue": {"...": "exact HOS04d snapshot"}
  },
  "current": {
    "processTable": {"...": "exact HOS04a snapshot"},
    "timerQueue": {"...": "exact HOS04d snapshot"}
  },
  "history": []
}
```

Each object shown with `...` is replaced by the complete snapshot specified by
its component contract; the ellipses are explanatory and are not valid fields.
No envelope, component-pair, or history object permits extra or missing keys.
The `profile` value is exactly `process-sleeper-wakeup-v1`. `initial` contains
the immutable starting snapshots; `current` contains their current composed
state. The profile `history` is an ordered array of successful normalized
profile requests only. Both initial and current component snapshots use the
exact HOS04a and HOS04d snapshot shapes. The initial queue must have no active
timers and empty history, so its `now` is zero; its configured capacity is
retained. The current queue's history contains exactly the queue operations
generated by successful profile requests, one per profile request.

Snapshot and fixture comparisons use normalized JSON value equality: object
key order is immaterial, array order is significant, and no omitted or extra
fields are ignored. This avoids requiring a cross-language byte serializer
while keeping every observable value and ordering exact.

Every active timer in the current queue must have this exact payload shape:

```json
{"kind":"process.sleep","pid":1}
```

The payload has no extra keys. Each active sleeper timer must name one
allocated process whose state is `blocked`, and no process may be associated
with more than one active sleeper timer. Every `blocked` process may instead
have no associated timer; such a process is outside this profile's control
and is never woken by it. No other timer payload is accepted. Timer snapshots
remain sorted by `(deadline, timerId)` as required by HOS04d.

On restore, both component snapshots are validated by their owning
components. The profile validates all cross-component associations and
replays its successful request history from the initial component snapshots.
The replayed process table and timer queue must exactly equal the stored
current snapshots. Invalid shape, component snapshot, association, or replay
is `E_INVALID_SNAPSHOT`; restore never repairs or normalizes inconsistent
state.

## Requests and validation order

Requests are plain JSON objects with exactly the listed keys:

```json
{"kind":"process.sleep","pid":1,"delay":3}
{"kind":"clock.advance","to":8}
```

Missing, additional, wrongly typed, or unknown fields are malformed. Their
error is `E_INVALID_REQUEST`. Shape, bounded JSON normalization, and integer
domains are checked before component lookup or semantic tests. Thus an
out-of-domain PID is malformed even when it would also be unknown, and an
invalid delay is rejected before process lookup.

### `process.sleep`

`pid` is a positive safe integer and `delay` is a positive safe integer. A
well-formed but unallocated PID fails with `E_PID_UNKNOWN`. An allocated
process must currently be `ready` or `running`; otherwise the request fails
with `E_PROCESS_NOT_SLEEPABLE`. These eligibility checks happen before any
candidate component operation.

For an eligible process, the profile stages `setState(pid, "blocked")` on a
detached HOS04a candidate and `schedule(delay, {"kind":"process.sleep",
"pid":pid})` on a detached HOS04d candidate. The operation succeeds only if
both candidate operations and the complete composed result/snapshot validate.
A timer-capacity or component-bound failure is propagated using the
component's stable error code. In particular, if the process candidate would
succeed but timer scheduling fails, the live process remains in its original
state and the live queue, histories, and effects remain unchanged. A rejected
request appends no profile history.

On success, the ordered profile effects are exactly:

```json
[
  {"kind":"process.blocked","pid":1,"from":"ready"},
  {"kind":"timer.scheduled","timerId":1,"deadline":3,"pid":1}
]
```

The profile does not expose mutable component objects. Its returned effects
and snapshots are detached JSON data.

### `clock.advance`

`to` is a nonnegative safe integer absolute virtual time. The profile stages
HOS04d `advance(to)` on a detached queue candidate. A target earlier than the
queue's current time propagates `E_TIME_REVERSED`; equal time is accepted.
For each expired timer, in the queue's `(deadline, timerId)` order, the profile
stages `setState(pid, "ready")` on a detached process-table candidate and
emits one effect:

```json
{"kind":"process.woken","pid":1,"timerId":1,"deadline":3}
```

The complete success effect list begins with
`{"kind":"clock.advanced","from":0,"to":3}`, followed by one
`process.woken` effect for each expired sleeper, in expiry order. The queue
has already selected and removed the expired timers in its candidate; an
invalid association or failed process update rejects the entire composite
candidate. Such an invariant failure is `E_INVALID_ASSOCIATION`, leaves both
live components and profile history unchanged, and exposes no partial effects.

A same-time advance succeeds and emits `clock.advanced` with equal `from` and
`to`; it wakes no process unless the queue snapshot already contains an
expired timer, which is invalid state. An unassociated blocked process is
never woken. Timers with tied deadlines wake in ascending timer ID order.

## Errors, effects, and atomicity

The stable error order is:

1. Malformed envelope, unknown operation, invalid key set, invalid numeric
domain, or HOS03 input-bound violation: `E_INVALID_REQUEST`.
2. For `process.sleep`, unknown valid PID: `E_PID_UNKNOWN`; then an existing
   process outside `ready`/`running`: `E_PROCESS_NOT_SLEEPABLE`.
3. Component semantic failures after eligibility checks are propagated with
their original codes, including `E_CAPACITY_EXHAUSTED`,
`E_DEADLINE_EXHAUSTED`, `E_TIME_REVERSED`, and `E_LIMIT_EXCEEDED`.
4. Invalid cross-component association while applying a staged advance:
   `E_INVALID_ASSOCIATION`.
5. Any valid request whose combined effects or candidate envelope exceeds the
   HOS03 JSON bounds: `E_LIMIT_EXCEEDED` before commit.

A rejected request has no effects and changes neither process records, queue
time/allocator/timers, component histories, nor profile history. The profile
stages operations on detached component candidates, validates each candidate,
checks cross-component invariants, and validates the full returned effects
and composed snapshot before a single commit. All returned JSON is detached
from internal state.

HOS04d v2 caps successful queue history at 10,000 operations, and each
successful profile request creates exactly one queue operation. Therefore
safe timer-ID exhaustion is unreachable in this v1 profile; it does not add a
separate timer-ID exhaustion error.

## Snapshot, replay, and continuation

The profile history stores successful normalized profile requests only, in
order. It does not store rejected requests or returned effects. Restore starts
from the stored initial component snapshots, validates and replays each
profile request, and compares the resulting component snapshots and
cross-component associations with the stored current state. It then accepts
new requests. A restored profile continuing from a pending sleep or from an
already-woken checkpoint must produce the same suffix effects and final
snapshot as uninterrupted execution.

This history is distinct from HOS03 Machine history. If a later HOS03 profile
wraps this reducer, HOS03 remains responsible for its logical ticks, queued
stimuli, machine snapshots, and trace. The wrapper must not turn a machine
tick into elapsed timer time.

## Acceptance

The shared fixture covers: tied deadlines and deterministic wake order;
unassociated blocked processes; a timer-capacity failure after a successful
process candidate with full rollback; same-time advance and backward-time
rejection; malformed/unknown/non-sleepable requests with no partial effects;
invalid timer-to-process associations on restore; and real snapshot/restore
continuation both while a sleeper is pending and after wakeup. Expected state
and effects are explicit compact JSON, hand-derived from the component
contracts. The fixture is conformance input, not an implementation, replay
trace source, scheduler, or host-facing API.
