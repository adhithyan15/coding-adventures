# HOS03f — Virtual I/O readiness and completion profiles

## Purpose and boundary

This specification adds two small modern I/O policies to the deterministic
HOS03 event machine: readiness notification and submitted-operation completion.
It teaches why these are different interfaces. Readiness says that an operation
may make progress now; completion says that an operation already submitted has
finished and has a result.

Both profiles are pure reducers over bounded JSON state and stimuli. Their
descriptors, requests, readiness, results, and time are virtual data. They do
not open sockets or files, wait on the host, invoke callbacks, or call an OS
event API. These profiles do not emulate epoll, kqueue, WSAPoll, IOCP, or any
other specific kernel interface.

This model is separate from HOS04b open-file descriptions. A virtual descriptor
is only a stable identifier within one profile state. It has no host descriptor,
shared file offset, inheritance, or reference-count behavior. A later explicit
composition may connect these ideas, but this profile does not depend on HOS04b.

The profile identifiers are `virtual-readiness-v1` and
`virtual-completion-v1`. They use the existing HOS03 machine contract: each
accepted stimulus consumes one logical transition tick, and its effects are
stamped with that logical tick by the machine.

When the HOS03 machine has no queued input, it supplies the generic stimulus
`{"kind":"clock.tick","data":{}}`. Both HOS03f profiles accept this exact
stimulus as an idle transition: profile state is unchanged, no profile effects
are emitted, and (for completion) virtual `now` is unchanged. The HOS03 machine
still advances its logical tick and records the stimulus in history. An
explicitly queued stimulus with this same shape has identical behavior. This
does not make an unknown kind or a `clock.tick` with extra data fields valid;
those remain malformed input and fail atomically. Only `clock.advance` changes
the completion profile's virtual time.

## Common input and error rules

Stimuli are data-only records with a string `kind` and the exact `data` fields
defined below. A malformed envelope, unknown kind, wrong field type, or extra
field is an HOS03 input-validation error: the transition is rejected and does
not change profile state, logical tick, pending stimuli, history, or trace.
Profile-level semantic rejection is different: for a well-formed known
operation whose target or requested state is invalid, the reducer returns its
state unchanged and one `io.rejected` effect. That is a successful logical
transition, so the machine advances and stamps the rejection at the new tick.

Identifiers are nonempty ASCII strings matching `[A-Za-z0-9._-]{1,32}`.
Ordering by identifier means ascending ASCII byte order. All profile integers
are finite HOS03 JSON numbers whose normalized numeric value is integral and in
the exact range `0..=9007199254740991`; booleans are not numbers. Decimal or
exponent spellings that normalize to the same exact integer value are
equivalent. `bytes` is additionally limited to `0..=1048576`. The readiness
profile has at most 32 open descriptors and 16 poll results per transition. The
completion profile has at most 32 open descriptors, 128 in-flight requests,
128 queued completions, and 16 dequeues per transition. These limits are part
of v1 and make the profile work finite and portable.

Rejection effects have this shape before HOS03 tick/profile stamping:

```json
{"kind":"io.rejected","data":{"operation":"descriptor.close","reason":"unknown-descriptor"}}
```

Each rejection reason below is stable. Rejection does not partially mutate the
profile, including its time, descriptor table, pending queue, or completion
queue. Malformed input never becomes `io.rejected`. When several semantic
conditions fail at once, the first condition in the operation-specific order
below determines the rejection reason.

## `virtual-readiness-v1`

The initial profile state is `{"descriptors":[]}`. Its state has this shape:

```json
{
  "descriptors": [
    {"id":"sock-a","interest":["read","write"],"readableBytes":0,"writable":true}
  ]
}
```

Descriptors are kept in ascending ID order. `interest` contains `read`,
`write`, or both, in that canonical order. `readableBytes` is the number of
simulated bytes available to consume. `writable` is a simulated readiness
input, not a claim that a real socket can accept a particular amount of data.
An ID must be unique among currently open descriptors. Closing it removes all
of its interest and readiness state; opening that same ID later is allowed and
creates a fresh descriptor with zero readable bytes and only the newly supplied
interest and writable value.

Supported stimuli are:

| `kind` | Exact `data` fields | Behavior |
|---|---|---|
| `descriptor.open` | `id`, `interest`, `writable` | Create an initially empty virtual descriptor. Duplicate ID or descriptor-capacity exhaustion rejects as `duplicate-descriptor` or `descriptor-limit`. |
| `readiness.inject` | `id`, `bytes` | Add simulated readable bytes. Unknown ID rejects as `unknown-descriptor`; a sum above the byte limit rejects as `byte-limit`. |
| `readiness.set-writable` | `id`, `writable` | Replace the simulated writable condition. Unknown ID rejects as `unknown-descriptor`. |
| `read.consume` | `id`, `bytes` | Consume exactly that many available bytes. Unknown ID rejects as `unknown-descriptor`; a count above available bytes rejects as `insufficient-readable-bytes`. Zero is valid, emits `read.consumed` with zero, and leaves profile state unchanged. |
| `descriptor.close` | `id` | Remove the descriptor. Unknown ID rejects as `unknown-descriptor`. |
| `readiness.poll` | `maxEvents` | Emit at most `maxEvents` ready descriptors, in ascending descriptor ID order. |

Successful operations emit these profile effects, in addition to the HOS03
machine's tick/profile stamp:

| Operation | Effect kind | Exact `data` fields |
|---|---|---|
| `descriptor.open` | `descriptor.opened` | `id` |
| `readiness.inject` | `readiness.injected` | `id`, `bytesAvailable` (new total) |
| `readiness.set-writable` | `readiness.writable-set` | `id`, `writable` |
| `read.consume` | `read.consumed` | `id`, `bytes`, `bytesRemaining` |
| `descriptor.close` | `descriptor.closed` | `id` |
| `readiness.poll` | one `io.ready` per ready descriptor, or `io.poll.empty` | For `io.ready`: `id`, `events`; empty data for `io.poll.empty` |

For `descriptor.open`, check duplicate ID before descriptor capacity. For
`readiness.inject`, check unknown descriptor before the resulting byte total.
For `read.consume`, check unknown descriptor before available byte count. The
other state lookups reject only as stated in the operation table.

A descriptor is readable when `read` is in its interest and
`readableBytes > 0`. It is writable when `write` is in its interest and
`writable` is true. One poll result coalesces both readiness bits for one
descriptor into one effect:

```json
{"kind":"io.ready","data":{"id":"sock-a","events":["readable","writable"]}}
```

`events` is ordered `readable`, then `writable`. A poll with no ready
descriptors emits one `io.poll.empty` effect. Polling does not consume bytes,
clear writable readiness, or otherwise mutate profile state. Repeating the
same poll without a state-changing stimulus therefore repeats the same
readiness result. Only `read.consume`, `readiness.set-writable`, or closing the
descriptor can change those conditions. Closing a descriptor discards any
unconsumed simulated readable bytes.

If more descriptors are ready than `maxEvents`, the profile returns the first
IDs in ascending order. The rest remain ready and can be observed by a later
poll. `maxEvents` must be an integer from 1 through 16; an out-of-range but
well-typed value is rejected as `event-limit`.

## `virtual-completion-v1`

The initial profile state is
`{"now":0,"descriptors":[],"issuedRequests":[],"pending":[],"completions":[]}`.
Its state has this shape:

```json
{
  "now":0,
  "descriptors":[{"id":"device-a"}],
  "issuedRequests":[],
  "pending":[],
  "completions":[]
}
```

Each queue is represented in canonical order. Pending requests are ordered by
`(dueAt, id)`; completions retain that same order. The profile accepts:

Each pending request and queued completion has the exact record
`{"id":string,"descriptor":string,"operation":"read"|"write","dueAt":integer,"resultBytes":integer}`.
The `issuedRequests` array contains IDs only, sorted ascending, including IDs
for canceled, dequeued, and completed requests.

Descriptor IDs are unique among currently open descriptors. Closing a
descriptor removes it from that array. Reopening the ID is allowed and starts
with a fresh virtual endpoint. A completion record already queued for an older
request remains unchanged; its unique request ID distinguishes it from work
submitted after reopening.

| `kind` | Exact `data` fields | Behavior |
|---|---|---|
| `descriptor.open` | `id` | Open a virtual endpoint. Duplicate ID/capacity errors are as above. |
| `descriptor.close` | `id` | Close an open endpoint only when it has no pending request. Unknown ID rejects as `unknown-descriptor`; a busy endpoint rejects as `descriptor-busy`. |
| `request.submit` | `id`, `descriptor`, `operation`, `delay`, `resultBytes` | Submit one `read` or `write` request. `delay` is an integer in `1..=1048576`; `resultBytes` is bounded by the common byte limit. |
| `request.cancel` | `id` | Cancel a pending request before it completes. A missing or already-completed request rejects as `request-not-pending`. |
| `clock.advance` | `to` | Move virtual time to an absolute, nondecreasing safe integer. |
| `completion.dequeue` | `maxItems` | Remove and report up to `maxItems` queued completion records, in canonical order. |

Successful operations emit these profile effects, in addition to the HOS03
machine's tick/profile stamp:

| Operation | Effect kind | Exact `data` fields |
|---|---|---|
| `descriptor.open` | `descriptor.opened` | `id` |
| `descriptor.close` | `descriptor.closed` | `id` |
| `request.submit` | `io.request-submitted` | `id`, `descriptor`, `operation`, `dueAt`, `resultBytes` |
| `request.cancel` | `io.request-cancelled` | `id` |
| `clock.advance` | `clock.advanced` | `from`, `to` |
| newly due request during `clock.advance` | `io.completion-enqueued` | `id`, `descriptor`, `operation`, `dueAt`, `resultBytes` |
| nonempty `completion.dequeue` | `io.completion-dequeued` | `id`, `descriptor`, `operation`, `resultBytes` |
| empty `completion.dequeue` | `io.completion.empty` | empty data |

`issuedRequests` is the ASCII-sorted set of request IDs ever submitted in this
profile state. IDs are unique for the lifetime of the state, including after
completion, dequeue, or cancellation. Submission when 128 IDs have already
been issued rejects as `request-limit`; this caps total work and keeps the
profile finite. Duplicate request IDs reject as `duplicate-request`. A request
for an unknown descriptor rejects as `unknown-descriptor`. If `now + delay`
would exceed the safe integer range, submission rejects as `time-overflow`.
All checks happen before mutation. Successful submission adds its ID to
`issuedRequests` and its record to `pending`.

For submission, semantic checks are ordered: duplicate ID, unknown descriptor,
issued-request limit, then due-time overflow. For descriptor open, duplicate ID
precedes descriptor capacity; for descriptor close, unknown ID precedes the
pending-request busy check. Cancellation checks that the ID is pending.

Submitting a request records `dueAt = now + delay`; it does not complete the
request and does not advance time. No other stimulus advances `now`. For
`clock.advance`, a target below the current `now` rejects as `time-reversal`
without changing time or either queue. Otherwise, the transition sets `now` to
the target and moves every pending request with `dueAt <= to` into the
completion queue, ordered by `(dueAt, id)`; requests not yet due remain
pending. Effects are emitted in this order: one `clock.advanced` effect, then
one `io.completion-enqueued` effect for each newly due request in canonical
order. A target equal to the current time is valid and may enqueue work already
due at that time.

`completion.dequeue` must request 1 through 16 items; an out-of-range value
rejects as `completion-limit`. Dequeue removes at most that many completions
from the front and emits one `io.completion-dequeued` effect for each. A second
dequeue cannot return the same completion. An empty dequeue emits one
`io.completion.empty` effect with empty `data`. Dequeueing does not change
virtual time. Closing a completion-profile descriptor is allowed after its
requests complete, even while their result records remain queued, because
those records contain all the completion data the profile exposes.

For time advance, a target below `now` rejects as `time-reversal`; otherwise
the check succeeds. For dequeue, an out-of-range item count rejects as
`completion-limit` before inspecting or removing queued items.

`io.rejected` effects use the common shape defined above. No successful
operation listed here emits any additional profile effect; this fixes trace
ordering and shape for portable replay.

The two phases are intentional: advancing time causes an operation to finish
and queues its result; dequeueing observes that result once. This bounded model
does not represent kernel-owned buffers, cancellation races, partial transfers,
or the exact cancellation contract of IOCP.

## Shared fixture and replay requirement

The compact fixture lives at
`code/specs/fixtures/virtual-io-v1/cases.json`. Its schema is version 1 and
contains one case for each profile. A case has `profile`, `stimuli`,
`budgets`, `expectedTick`, `expectedState`, and `expectedEffects`, using the
same meanings as the HOS03 profile corpus. `budgets` partitions transitions;
the values sum to the number of stimuli. `restoreAfterBudget` is a positive
1-based index into `budgets`, smaller than the number of budget entries. A replay harness runs through that budget, takes
the normal HOS03 snapshot, restores it with the same profile, and runs all
remaining budgets. The restored continuation must match the uninterrupted
case's final state, tick, and complete ordered effect trace. This exercises a
nonempty queued suffix and history replay rather than a terminal snapshot.

The readiness case must show repeated readiness before consumption, coalesced
bits, ID ordering/capping, and a semantic rejection with no profile-state
change. The completion case must show no early completion, equal-deadline ID
ordering, one-time dequeue, cancellation before due time, and a time-reversal
rejection with no state or queue change. Both cases keep logical transition
tick visible separately from virtual `now`: only `clock.advance` changes the
completion profile's virtual time, while every accepted stimulus (including a
semantic rejection) consumes one logical tick.

## Fidelity and non-goals

These are teaching policies, not native backend wrappers or a claim that one
interface is superior. They deliberately omit edge-triggered/one-shot
readiness, kqueue filters, WSAPoll quirks, IOCP association and buffer lifetime,
worker concurrency, sockets, bytes on the host, and guest syscalls. Native
network packages remain outside this portable state machine. A later profile
must name and test any such OS-specific rule rather than infer it from this
generic contrast.
