# D18R — Chief of Staff Supervision Tree and Leadership

## Overview

Chief of Staff is an OTP-shaped supervision tree with encryption and sandboxing
added. This spec fixes the vocabulary, states the tree's structure, and defines
the two properties the tree does not yet have: **surviving the death of its own
root**, and **placing agents on a supervisor that can carry them**.

It is deliberately ordered so that each part is useful on its own. Leader
election — the part that looks most interesting — is specified last and needed
least, for reasons the "Do you need consensus" section gives.

**Depends on:** D18 Chief of Staff, D18D Tool API, D18T Durable Epoch
Activation, VLT03 Vault Key Custody, VLT07 Vault Leases.

**Supersedes nothing.** It names structure that already exists and adds to it.

---

## Terminology

The word "host" is already taken. `chief-of-staff-host` is *"concrete
authenticated child host for D18 Chief agent packages"* — the sandboxed child
process that runs exactly one agent. Using "host" for the root of the tree as
well would give one word two meanings in a document about who supervises whom.

This spec therefore uses OTP's vocabulary, made specific:

| Term | OTP analogue | What it is |
|---|---|---|
| **daemon** | application | The OS-level service. Starts the root supervisor and nothing else. |
| **root supervisor** | top supervisor | First process spawned. Holds vault custody, spawns branch supervisors, receives every agent-launch request, verifies signatures, and places agents. |
| **branch supervisor** | intermediate supervisor | Supervises a set of agent hosts. Reports capacity. Eligible, if a voter, to become root. |
| **agent host** | worker | One sandboxed child process running one agent package. This is today's `chief-of-staff-host`. |
| **agent** | — | The signed package an agent host runs. |

Two more, from Raft, used only in the leadership sections:

| Term | What it is |
|---|---|
| **term** | A monotonically increasing integer identifying one leadership period. Every root supervisor acts under exactly one term. |
| **voter set** | The fixed subset of branch supervisors eligible to elect and to be elected. Not every branch supervisor is a voter — see "Membership is fixed". |

Where this document says *leader* it means the root supervisor of the current
term.

---

## The tree

```text
daemon                          OS service. Starts one child and restarts it.
  |
  +-- root supervisor           term N; vault custody; signature checks; placement
        |
        +-- branch supervisor A
        |     |
        |     +-- agent host    (weather)
        |     +-- agent host    (email)
        |
        +-- branch supervisor B
              |
              +-- agent host    (smart home)
              +-- agent host    (calendar)
```

Smart home appears in that tree as a leaf, next to weather and calendar, with
nothing above it that knows what it is. That is the whole point of the diagram.

### Everything domain-specific is an agent

The tree is generic. It knows about packages, signatures, capacity, and
restarts. It knows nothing about weather, email, or smart homes.

This is not aspirational: it is a correction. Today the supervisor tier
dispatches through one hardcoded `Arc<dyn HostDataPlaneDispatcher>`, and in the
shipping path that dispatcher is the smart-home tool bridge. Smart home is
therefore welded into the tree rather than running on it. It must become an
agent like any other, reached through the D18D tool surface, so that the
supervisor tier has no reason to know it exists.

The consequence worth stating plainly: **a generic tree means the tool surface
must be profile-backed.** A supervisor that dispatches one hardcoded surface
cannot host arbitrary agents, because there is no per-agent statement of what
that agent may call. See D18D section 7.1 V4, and `SupervisedOrchestratorRuntime`
in `chief-of-staff-host-runtime`, which already models this and has no consumers.

---

## Restart: the property OTP actually gives you

**Correction, 2026-08-18.** An earlier version of this section claimed restart
was unimplemented at every level. That was wrong, and it was wrong in a way
worth recording, because it briefly drove an implementation: I searched
`chief-of-staff-process-supervisor` for `restart`, found nothing, and concluded
restart existed nowhere. It exists one layer up.

`chief-of-staff-service-reconciler` implements the policy in full —
`restart_after_exit` is exactly the `Always` / `OnFailure` / `Never` decision,
and it drives `start_instance` for exited hosts, stale-heartbeat hosts, and the
absent-host backoff gate. It also keeps a durable `restart_count` and
`last_restart_ns` per host, and quarantines a host whose counter is exhausted.

So R1 and R3 below **already hold**, at the reconciler:

- **R1** is `restart_after_exit`, per registration, from the signed manifest.
- **R3** holds because every restart goes through `start_instance` →
  `ProcessHostSupervisor::start` → `spawn_verified`, which re-checks the
  signature and the digest against the registration.

What is genuinely missing is **R2**: a *rate* bound. The existing counter is a
lifetime tally that quarantines on integer exhaustion, which is not an intensity
bound — a host crash-looping four times a second and a host crashing twice a day
reach it identically, one in minutes and one in centuries.

The rule that follows for anyone building here: **the restart authority is the
reconciler.** A second one in the supervisor is not a gap being filled, it is a
competing decision below the layer that owns quarantine, backoff, and the
durable counter — and it silently bypasses all three. R2 belongs where R1 already
is.

### Restart rules

**R1 — every supervised process has a restart policy.** One of `permanent`
(always restart), `transient` (restart only on abnormal exit), or `temporary`
(never restart). Default is `transient`: a supervisor that restarts a process
which exited deliberately will restart it forever.

**R2 — restart intensity is bounded.** More than `max_restarts` within
`max_seconds` and the reconciler stops restarting the host and quarantines it.
Without this a crash-looping agent consumes the machine while looking healthy —
the supervisor is, after all, doing its job.

This is the one rule here that is not yet implemented, and it belongs in
`chief-of-staff-service-reconciler` beside `restart_after_exit`, where it
composes with the quarantine and backoff already there. Implementing it in the
supervisor instead creates a second restart authority that bypasses both.

Giving up must not be a hard error out of an observation method. The reconciler
walks every host per tick; a per-host failure that aborts the walk takes every
*other* host down with it, and an agent that can crash itself on demand can then
disable supervision for the whole deployment. Quarantine is per host and
recorded; that is the shape to follow.

**R2a — an undecodable registry record is one host's failure, not the daemon's.**
The same argument applies to the registry the walk starts from. `serve`
reconciles once before it accepts any request, so if one stored record fails to
decode (bit rot, a torn write, a restored backup, a version downgrade — the
daemon cannot rewrite a record it cannot read) and that aborted the listing, the
daemon would never come up and there would be no control plane left to repair
it. The reconciler therefore walks `ServiceRegistry::list_entries`, which
returns each record's outcome individually; the strict `list` is unchanged for
callers that want all-or-nothing. Rules:

- A record whose key names a valid host but whose body does not decode becomes
  a `ReconcileAction::Failed` outcome for that host, with a bounded,
  fixed-vocabulary diagnostic. Its `status` is absent (`None`), because the
  stored status is exactly what could not be read; reporting a guessed one
  would be false.
- A record whose key is itself unusable (wrong prefix, not a valid host name)
  cannot be attributed to a host. It is listed in `ReconcileReport::
  unreadable_records()` with the same kind of diagnostic, so it is never
  dropped silently. The key is not echoed: it is attacker- or rot-controlled.
- **Desired state of an undecodable record is "unknown", and unknown means
  hands off.** The reconciler never starts and never stops a host on the
  strength of a record it could not decode, and does not call the supervisor
  for it. A process already running for that host is left alone rather than
  stopped: killing a healthy agent because its bookkeeping rotted turns a
  storage fault into an outage, and the operator can still repair the record
  and let the next tick decide.
- Record contents are never echoed into errors or reports.
- Store-wide failures (backend error, more than 4096 hosts) still fail the
  whole call: there is no per-host attribution for them.

**R2b — a stop the reconciler issued for relaunch is relaunched.** When the
heartbeat is stale and the policy is `on-failure` or `always`, the reconciler
stops the host and persists `Restarting`, with the stopped process still
recorded. That status is the reconciler's own marker: "relaunch this host". A
host that honours the Terminate frame exits cleanly with code 0, so on the next
tick the exit must not be put through the ordinary exit-code test, which would
read `on-failure` + code 0 as a deliberate exit and leave a host whose desired
state is still Running stopped for good. The rule is:

> An exit observed while the persisted status is `Restarting` **and** a process
> is still recorded against it is relaunched regardless of exit code and
> policy.

The process-id condition separates this from the other writer of `Restarting`,
`start_instance`, which records it with *no* process while a relaunch is in
flight; an exit seen then is an ordinary exit and obeys the policy. A stop need
not finish within the tick that asked for it: a tick that sees the host still
`Stopping` keeps `Restarting`, rather than overwriting it with `Stopping`.

The relaunch is an ordinary restart: it passes through `start_instance`, so the
restart-window, lifetime counter and quarantine of R2 apply unchanged. The
restart is charged **once, at the relaunch** (`start_instance`); the stale stop
charges nothing. A host that keeps going stale therefore spends its budget one
relaunch at a time and is quarantined when it runs out, exactly as a crash loop
is. Operator intent is unaffected: a host whose desired state is Stopped is
drained, never relaunched, whatever its status. Under `never` a stale host is
drained to `Stopping` and is not relaunched, as before.

**R2c — a failure that does not stop the daemon is still reported, and a
repeating one is slowed down.** R2 and R2a turn one host's failure into data so
that it cannot stop the walk. Data that nobody reads is silence: a host whose
`inspect` or `stop` fails was retried every tick for ever, and a partial storage
outage failed every host with no signal at all. So:

- **Reporting.** The scheduler reads every report it produces and emits events
  to an observer that is injected at construction; the daemon's sink writes one
  line per event to standard error. An event carries the host name, a failure
  class (`inspect`, `start`, `stop`, `future-observation`, `registry`,
  `corrupt-record`) and a diagnostic of at most `MAX_DIAGNOSTIC_BYTES` with no
  control characters, line or paragraph separators (U+2028, U+2029) or
  bidirectional controls (U+202A to U+202E, U+2066 to U+2069). Record bytes and
  unusable keys are never included. The write is synchronous on the scheduler
  thread: a standard error that is not drained stalls supervision until it is.
  An operator's own `reconcile_once` returns its report to the operator and is
  not fed to the observer.
- **Deduplication.** A host is reported when it starts failing, when its failure
  class changes, and when it recovers. Every 720 scheduled ticks (one hour at
  5 s) each host still failing is reported again with the number of failed
  attempts. In one such window a host gets at most 6 transition events, except
  that the first failure of each class in a window is always reported, so that
  cheap fail-and-recover pairs cannot silence a different failure. Further
  transitions are counted, and the summary carries the count and names their
  classes, so a host that flaps cannot flood the log. Unreadable records have
  no name, so they are reported when the set of their diagnostics changes, when
  it becomes empty, and by count in the periodic summary.
- **Whole-store failure.** A tick is *failing* when no host succeeded, at least
  two hosts or records are failing or backed off, and at least one of them was
  attempted. After 3 consecutive failing ticks one `storage unhealthy` event
  replaces the per-host ones (which are held back from the first failing tick).
  It carries the number failing and one sample class and diagnostic (the cause
  may be the process authority rather than storage, and the class says which).
  It ends with `storage recovered` after 3 consecutive ticks on which some host
  succeeded; hosts still failing are then reported individually. If fewer than
  two hosts or records remain failing or backed off with none succeeding
  (hosts were removed), it ends at once with `storage signal cleared`, which
  claims no recovery. A tick on which all of two or more were backed off is no
  evidence either way. Storage changes have their own budget of 6 per window,
  and the summary reports the number withheld.
- **A tick that fails as a whole** is reported before the daemon stops, as it
  already did: as `storage unhealthy` when the failure is internal (the
  registry cannot be listed), and as a regressed monotonic clock, not storage,
  when it is that.
- **Backoff.** After 3 consecutive failures the scheduled tick skips that host
  for 1, 2, 4, ... scheduled ticks, up to 60. A skipped host is not inspected,
  started or stopped, and is listed in the report as backed off, so it is not
  mistaken for recovered or removed. A success resets it. Backoff counts
  scheduled ticks, not wall time.
- **What backoff never delays.** (1) A host whose desired state is `Stopped`:
  a stop the operator asked for is attempted every tick. (2) A quarantined
  host: its stop is containment. (3) A `start` failure: starts are already
  charged to the R2 ledger, and spacing them out would keep R2 from ever
  tripping. (4) A `stop` failure: the stale-heartbeat stop (R2b) and the
  package-mismatch stop are containment too. (5) Anything after an operator
  action: registering, reloading, deregistering, changing desired state (even
  to the current value) or wiring a pipeline forgets that host's history, a
  changed registration does the same, and an operator's `reconcile_once`
  forgets all history and attempts every host.
- **Residual risk.** A backed-off host is not inspected, and `inspect` is what
  reaps an exited process and kills one whose request pump has faulted. Both
  can therefore be delayed until the next attempt: up to 60 x
  `health_check_interval` (five minutes only at the 5 s interval). And an
  unhealthy state whose successes never run 3 ticks in a row (every other host
  broken and the last one alternating) stays in force, with per-host events
  held, until that changes.

**R2d — an operator can repair a corrupt record, and nothing else can be harmed
by the repair.** R2a keeps a corrupt record from stopping the daemon and R2c
reports it, but every ordinary operation on a record has to decode it first:
`register` (which reads the existing record on conflict), `set_desired_state`,
`reload` and `deregister` all fail on it, and the strict listing failed
altogether. So:

- **Seeing it.** `list_hosts` (`agents` on the command line) lists every record.
  A corrupt one appears as `host_name` (null when its key is unusable),
  `corrupt: true`, the same bounded and sanitised diagnostic as R2c, and the
  record's storage `revision`. Never its bytes or an unusable key.
- **Two explicit repairs.** `deregister_corrupt_host(name, revision)` removes
  the record (`deregister HOST --corrupt-revision REV`).
  `replace_corrupt_host(registration, desired_state, revision)` overwrites it
  (`register ... --replace-corrupt REV`). Each is authorized as its own
  operation. `register` and `deregister` without a revision are unchanged and
  still refuse a corrupt record.
- **Why replace is explicit.** A `register` that silently overwrote whatever it
  could not decode would discard a record on the strength of this binary's
  inability to read it, which includes a record written by a newer version
  before a downgrade. Naming the revision is the operator saying which bytes
  they looked at and mean to discard.
- **Fail closed.** The record is read first. If it is missing the repair is
  `not found`; if its revision differs from the one named, or it decodes, the
  repair is refused with `conflict` before anything is stopped or written. The
  delete or write then carries the revision, so a writer that gets in between
  wins. A valid record can therefore never be removed or replaced by a repair.
- **No orphaned process.** Both repairs ask the supervisor to stop whatever runs
  under the name, and while it has not been reaped they fail with `conflict` and
  leave the record. The operator repeats the command; the repeat is also what
  reaps the exit or enforces the graceful-stop timeout, because the reconciler
  never inspects a corrupt host. Desired state is not consulted: it is part of
  what cannot be read.
- **What is lost.** A replacement starts from nothing: observation, restart
  ledger and quarantine are reset.
- **History.** A repair forgets the host's backoff. Reporting deduplication
  needs no separate action: the next scheduled tick reports the replaced host as
  recovered, or drops the deregistered one.
- **Not covered.** A record whose key is not a valid host name cannot be
  addressed by either operation and needs repair in the store itself, as does
  damage that makes the storage backend fail the whole listing.

**R3 — restarting an agent host re-verifies the package.** Every launch
already checks the signature and re-checks `package.digest()` against
`registration.package_hash()`. A restart is a spawn and takes the same path. A
restart that trusted the previous verification would let an attacker who can
replace a file on disk wait for a crash.

**R4 — the daemon restarts the root supervisor.** This is the single-machine
answer to root death, and it is strictly simpler than election: no votes, no
split brain, no fencing. It is also the OTP answer. What it does not survive is
the machine.

Note the asymmetry R1–R3 create: agent hosts are supervised by a reconciler that
tracks them durably, while the root supervisor is supervised by the daemon and
tracked nowhere. R4 needs its own intensity bound, or a root that crash-loops
takes the machine with it just as surely as an agent would.

### Liveness while a host waits on a request (host-request pump)

A host is single-threaded and heartbeats only between steps. A step that needs
N data-plane round trips (receive, completion, publish, acknowledge, tool
calls) therefore sends no heartbeat for its whole duration. Two defects
followed from servicing those requests only inside the reconcile tick:

1. **Latency.** Each request waited, on average, half a tick to be read, and a
   host waiting on N replies took up to N ticks.
2. **False staleness.** With `health_check_interval = 5000` ms the staleness
   bound is 3 x 5 s = 15 s. A four-round-trip step needs about 20 s, so the
   reconciler stopped a healthy host as `Restarting`, charged the restart to
   the R2 window, and five of them in a minute quarantined it. A slow local
   model completion alone could do the same. Tests hid it by using a 20 ms
   interval.

Rules (named, not numbered, so they do not collide with R-numbers in flight):

- **Pump.** Each owned instance has its own *host-request pump*, a thread
  started with the instance and ended with it. It alone reads the instance's
  record queue, authenticates each frame, applies the per-host request budget
  and hands the request to the broker relay or the dispatch worker. It reads
  no faster than the host's frame budget allows (see **Frame budget**). Request
  service no longer depends on the reconcile cadence. The pump never takes the
  daemon's control-plane lock and never waits on a dispatcher.
- **No waiting under the control-plane lock** (issue 22138). The daemon calls
  the supervisor with that lock held, and every API request and tick needs it,
  so neither `start` nor `stop` waits for a host.
  - `start` returns with the instance `Starting`, before any process exists
    (**Nor for the package**, below). The launch spawns the process. The
    pump does the secure bootstrap: it sends the offer, reads the hello, and
    sends package trust and launch bindings. A host that has not said Ready by
    the bootstrap timeout, measured from the spawn, is ended by the next
    `refresh`, which reports why. A launch failure is therefore returned by
    `inspect`, not `start`. The supervisor says it is one (the host was ended
    before it was ever Ready), and it is still classed `start`: reported as
    such, and, as R2c (3) says, never backed off. A host that ended before the bootstrap
    finished is recorded with no exit code, so restart policy treats it as a
    failed launch, and the relaunch is charged to the restart window as usual.
  - `stop` sends Terminate and returns with the instance `Stopping`. A later
    `refresh` reaps it, or kills it once the graceful-stop timeout has passed.
    A host with no channel yet is killed at once. `start` refuses a `Stopping`
    host, and a host cannot be reloaded or deregistered until it has exited.
    While a host is `Stopping`, the reconciler keeps the `Restarting` mark of a
    stop it issued in order to relaunch.
  - Both timeouts are therefore enforced with the granularity of the reconcile
    tick (the hello deadline is also checked by the pump).
  - Daemon shutdown drops the supervisor, which kills and reaps every host,
    `Starting` and `Stopping` ones included.

- **Nor for the package** (issue 22681). Verifying a package reads and hashes
  every file in it, so its cost grows with the package and the storage's
  speed. The first `start` hands that to a preparation thread and returns. No
  process exists yet: `inspect` reports the host `Starting` with no process id.
  The reconciler answers that observation by calling `start` again, on each
  tick, for as long as the host is wanted and not in quarantine. It charges
  nothing to the restart window: the first call's claim already paid. The call
  that finds the verdict **commits** the launch under the lock.
  - **`inspect` never commits.** Queries, `health_check`, `reload`,
    `deregister`, and the tick for a host the operator has since stopped, all
    `inspect` first. None of them can launch anything.
  - **What the preparation thread does** only reads: the package (signature,
    digest against the registration, manifest, tier ceiling) and the immutable
    keyring. It reads no durable state, so an unwanted result is simply
    dropped.
  - **What the commit does, under the lock**, in one critical section: resolve
    the launch and pipeline bindings, check for a live broker, spawn the host,
    hand the broker's launch to its relay thread, and start the pump.
    Bindings stay here because the lock is what orders them against `wire` and
    `unwire`; reading them early would need the same read again to revalidate.
    The spawn stays here because it must follow those checks with nothing in
    between. It waits on nothing but, briefly, the process-wide spawn lock.
  - **Revalidation.** A verdict is used only for the exact registration it was
    asked for, and only if nobody stopped the host meanwhile; otherwise the
    package is verified afresh. A host has at most one preparation thread,
    however often it is stopped and started while its storage is slow. A
    second `start` while one runs does nothing more, and a different package
    hash is refused (`ActivePackageMismatch`), as for a running host.
  - **A package changed after its verification** does not pass: the host
    verifies it again itself and must report the registered digest before it
    is Ready (D18S). The bytes that may run are the same as before; only the
    time between the two checks is longer.
  - A verification, gate refusal or binding failure is returned by the
    committing `start`, so it is classed `start` and recorded exactly as
    before. It now arrives one or more ticks after the claim, and a launch
    takes at least one tick longer.
  - **At most four packages are verified at once** by default
    (`DEFAULT_MAX_CONCURRENT_VERIFICATIONS`,
    `with_max_concurrent_verifications`). A verification holds its whole
    package in memory, and at daemon start every wanted host asks at once. A
    host waiting for a slot is reported as any host being prepared, and slots
    go to the oldest request. A withdrawn request is removed as soon as it has
    no thread running.
  - There is no deadline on the verification itself, and a thread blocked in a
    read cannot be cancelled. A verification that never returns (a FIFO in
    place of `PUBKEY_ID` or `SIGNATURE`, a dead mount) leaves its host
    `Starting`. Stopping the host withdraws the request, but **the name cannot
    be started again until the daemon restarts**, because its thread is still
    running. It also keeps its verification slot: as many stuck packages as
    there are slots stop every later launch. The remedy is to remove the FIFO
    or repair the mount, then restart the daemon.

- **Nor for a broker** (issues 22645 and 22659). The commit spawns the host and
  hands the broker's launch (P2.6d-2b) to the broker's relay thread, then
  returns. The host needs nothing from the broker's Ready, so the two proceed
  at once; what is kept is that the host is *offered* nothing until the broker
  is verified.
  - **What still runs under the lock** is what reads or changes state the lock
    protects: resolving the binding, refusing a second live broker for the
    agent *or for any channel it may write*, and the in-memory check that every
    bound channel has a key declared.
  - **What runs on the relay thread**, one step after another: abandoning the
    previous broker's reservations (issue 22681), the secret directory check, opening the key files, hashing the broker binary through
    its open descriptor, preparing its confinement, executing that
    descriptor, Bootstrap, and the whole Ready check. The disk work costs time
    in proportion to the binary's size and the storage's speed, and none of it
    needs the lock. The hash and the exec are still adjacent steps of one
    thread, so moving them opens no new window between check and use (D18S).
  - **Why the abandon may run there.** A reservation may be given back only
    once no earlier broker can commit it, and never one a newer broker has
    made. The check under the lock establishes the first, and doubles as a
    claim for the second: until this relay thread finishes, no other broker is
    launched for the same agent or for a channel this one may write, so none
    can reserve there. Channels are compared, not only agents, because a
    rewire can hand a channel to another agent while the old thread is still
    about to abandon on it. The claim is kept even after the host's entry is
    replaced. The abandon happens before the broker exists, so before it can
    reserve.
  - The host's pump waits for that verdict before it sends the offer, so no
    package trust, launch binding or request passes to a host whose broker is
    unverified.
  - The broker's deadline is its ready timeout, counted from its start, never
    later than the host's bootstrap deadline. That host deadline is counted
    from the host's spawn, so it now also covers verifying the broker: a
    broker whose storage stalls is bounded by it.
  - A broker that cannot be started (reservations, secret directory, key file, binary,
    confinement, spawn), misses its deadline, sends anything but a passing
    Ready, or exits is a launch failure: the next `refresh` kills and reaps
    host and broker and returns `BrokerLaunch`, classed `start` like any
    other. Until that refresh a refused broker still runs, as after any other
    relay fault. `start` itself still fails for a broker whose channel has no
    key declared.
  - `stop` and daemon shutdown end both processes at once during this phase. A
    broker not started yet is cancelled: nothing waits for its thread, the
    thread ends whatever it starts before any Bootstrap, and until it finishes
    the agent gets no other broker (`BrokerBusy`).
- **Short joins that remain.** Ending a host joins its reader and pump
  (`READER_JOIN_DEADLINE`, 2 s each) and stops its broker's relay (2 s), after
  the processes are killed, so they normally finish in milliseconds. A thread
  still running at its bound is left behind.
- **Frame budget** (issue 22506). The request budget bounds what a host is
  *served*, not what it costs to listen to it: heartbeats were not charged, and
  an over-budget request was still decrypted, refused and encrypted again, as
  fast as the host could write. So every frame the pump reads, of any kind, is
  also charged to a second token bucket, before it is decrypted (its kind is
  not known until then). The default is a burst of 256 frames, refilled at 128
  a second, on the supervisor's clock: twice the request budget, and far above
  a legitimate host (idle, about five frames a second). A frame over it is not
  refused and its host is not ended. The pump holds it and waits, through an
  injected pacer, until a token is there. The bounded queue fills, the reader
  blocks, the pipe fills and the host's own write blocks.
  - The wait is taken in slices no longer than the stop flag's poll, so
    stopping the pump does not wait for a token. Once the host is gone the
    pump reads what is left unpaced, so ending a host is not held up.
  - It cannot deadlock against the supervisor's writes, which are only queued
    to the writer thread, and no deadline depends on the pump: `refresh` ends
    a host by killing it.
  - The handshake's one record (the hello) is not charged.
  - The budget counts frames, not bytes. A host sending frames of the maximum
    size is bounded to the frame rate, not to a byte rate.
  - The supervisor counts each host's paced frames, for the audit record.
- **Bounds preserved.** Record size, queue capacity, the request budget, one
  outstanding request per host and per-host ordering are unchanged: the pump is
  one thread per host reading one FIFO queue, and the request budget is owned
  by it.
- **Ending.** `refresh` still owns the process: it reaps exits, ends a host
  whose pump recorded a fault (framing, control, broker, dispatch), and
  performs the transitions. A fault ends the host at the next refresh, as a
  dispatch fault always did. The pump ends when its queue closes, on a fault,
  or when the instance finishes; the instance joins it (bounded) so no pump
  outlives a restart. A pump that panics records a fault like any other, and a
  poisoned lock ends the host too: a host that can no longer be served is never
  left reported alive.
- **Liveness.** The supervisor reports as a host's last heartbeat the latest of
  its last heartbeat and its last authenticated frame (a request is proof of
  life), and *now* while a request of that host is in flight, up to a bound
  (below). A host waiting for its answer is blocked on the supervisor, not hung.
  The supervisor also stamps
  its own clock when it answers, and counts that "last answered" time: otherwise
  liveness would fall back to the request's arrival as soon as the answer was
  sent, and a tick before the host's next frame would stop a healthy host after
  any request longer than the maximum heartbeat age. The reconciler's staleness
  check is otherwise unchanged. Because the pump runs concurrently with the
  tick, a liveness stamp may be a little later than the tick's own clock
  reading, so the reconciler tolerates a heartbeat ahead of `now` by up to the
  maximum heartbeat age (more than that is still a `FutureObservation`).
- **In-flight bound** (issue 22506). A request counts as *now* only for
  `max_in_flight` after it arrived, on the supervisor's clock. The
  dispatcher's own timeouts are not enough: the Ollama timeout applies to each
  socket step, not to the whole request, so a wedged or trickling dispatch kept
  its host `Running` for good. Past the bound the reading stays at the arrival
  plus `max_in_flight` (beside the other readings), so the host ages and goes
  stale through the ordinary check; there is no separate kill. The default is
  15 minutes: three times the five minutes an operator may give one Ollama
  socket step (connect, write and the unstreamed reply), and far above any tool
  call.
- **Residual risk.** A dispatch that never returns still occupies its host's
  dispatch worker after the host is ended, so that host's restart is refused
  (`DispatchBusy`) until it returns. A tool call does not do this: the
  dispatch worker waits for it no longer than the tool's deadline (D18S P2.6d-4
  "Tool deadlines"), though the abandoned handler may keep its tool worker.

---

## Custody: the part that decides whether failover is possible

The root supervisor holds the vault connection. If a branch supervisor is
promoted, it needs the vault, and this is where automatic promotion either works
or does not.

VLT03 derives the vault master key from a passphrase or biometric via Argon2id
and **never stores it**. A promoted supervisor cannot re-derive it. So there are
exactly three options, and the choice is architectural rather than incidental:

1. **Promotion requires the user.** Honest, simple, and defeats the purpose —
   unattended failover is the reason to build any of this.
2. **The vault is its own process with its own lifecycle**, and "custody" means
   holding a connection rather than holding the key. Then promotion is
   reconnection. This moves the problem rather than solving it: the vault
   process is now the single point of failure.
3. **The key is shared in advance, k-of-n.** Each voter receives one share at
   startup. Promotion reconstructs the master key from a quorum of shares.

**This spec chooses (3).** `coding_adventures_shamir` already implements k-of-n
over GF(2⁸) with the property that fewer than k shares reveal nothing about the
secret — not "less information", *nothing*.

### Custody rules

**C1 — shares are distributed at startup, before any agent runs.** A share
handed out during an emergency is a share handed out by a process that may
already be the thing failing.

**C2 — k is a quorum of the voter set, and k > n/2.** Two disjoint quorums must
be impossible, or two leaders can each reconstruct the key.

**C3 — a share is not a capability.** Holding one grants nothing. Only
reconstruction does, and reconstruction requires k. This is what makes it
acceptable to hand shares to processes that are individually less trusted than
the root.

**C4 — reconstruction is fenced by term.** A supervisor may only reconstruct
after winning an election, and the reconstructed key is bound to that term. See
fencing below. Reconstructing without a term is how a compromised quorum steals
the vault at leisure.

**C5 — the old leader's key material is invalidated on term change**, to the
extent the vault can enforce it. See F2.

---

## Fencing: what actually prevents two leaders

Voting does not prevent split brain. A leader that is GC-pausing, swapping, or
merely slow is indistinguishable from a dead one, so a live leader can be voted
out while still running — still holding vault custody, still spawning agents.

The property needed is not agreement but **fencing**: the new leader must be
able to stop the old one from acting, without the old one's cooperation.

D18T already implements exactly this mechanism for channel epochs. Its core
invariant is that the active epoch lives in the *same versioned record* as the
pending write, so publication and activation contend on **one** compare-and-swap
and exactly one wins. A separate mutable "epoch head" is non-conforming because
two independent CAS operations cannot exclude each other.

Leadership terms are the same shape and should reuse it.

### Fencing rules

**F1 — every request the root supervisor makes of the vault carries its term.**

**F2 — the vault records the highest term it has seen and refuses any request
from a lower one.** This is what makes the old leader harmless: it does not need
to notice it was replaced, and it does not need to be reachable to be stopped.

**F3 — the term advances by compare-and-swap on the record that also holds
whatever the term authorises**, per D18T. Advancing the term and acting under it
must not be two operations, or the window between them is the bug.

**F4 — an agent host spawned under term N is terminated when the term
advances**, unless it can be re-adopted by the new leader. An orphaned agent
holding a lease minted under a dead term is a capability nobody is tracking.

**F5 — fencing is required; election is optional.** A single-machine deployment
using R4 still wants F1–F4, because a restarted root supervisor is a new leader
and the old one may still be exiting.

---

## Do you need consensus?

Probably not yet, and the honest answer shapes the build order.

Raft earns its complexity when the failed component is a **whole machine**, so
no local parent survives to restart it. If Chief of Staff runs as one daemon on
one laptop, the daemon *is* a surviving parent, R4 covers root death, and an
election protocol adds a distributed-systems failure surface to a problem that
does not have one.

Election becomes necessary when either is true:

- the tree spans machines, so a machine loss takes the root with it; or
- the root must survive daemon death, e.g. the daemon is itself being upgraded.

Until one holds, **implement R1–R4 and F1–F4 and stop.** They deliver the
crash-survival the architecture is named for. Election delivers survival of a
failure mode that does not exist yet on one machine.

---

## Election

Specified for when it is needed, not before.

**E1 — membership is fixed.** The voter set is configured, not derived from the
live branch-supervisor set. Raft's hardest correctness problems are membership
changes, and a voter set that grew and shrank with load — which is exactly what
capacity-driven supervisor spawning would do — would be changing membership
constantly and for reasons unrelated to consensus. Voters are a small fixed set;
branch supervisors may be spawned and reaped freely without touching it.

**E2 — a candidate must win a quorum of the voter set**, the same quorum as C2,
so that winning an election and reconstructing the key are the same threshold.

**E3 — the winner's first act is to advance the term** (F3), before
reconstructing custody (C4) and before accepting any placement request.

**E4 — a replacement branch supervisor is spawned for the promoted one**, so
capacity does not silently shrink by one on every failover.

**E5 — a supervisor that loses an election it started steps down and does not
retry until it has seen a higher term.** Retry storms among peers that cannot
reach a leader are how election protocols convert a slow leader into no leader.

---

## Placement

The root supervisor receives every agent-launch request, verifies the package,
chooses a branch supervisor, and delegates the spawn.

**P1 — verify before placing.** Signature and digest checks happen at the root,
once, before any branch supervisor is asked to do anything. `spawn_verified`
already does this; placement must not create a path around it.

**P2 — "overloaded" must be defined before it can be honoured.** There is no
resource accounting anywhere in the tree today, so placement currently has no
data to place on. At minimum a branch supervisor reports its live agent-host
count and its restart-intensity budget consumed. Anything richer — memory, CPU —
is a later refinement, and this spec deliberately does not invent a metric it
cannot yet measure.

**P3 — placement is advisory, spawning is authoritative.** The chosen branch
supervisor may refuse (it may have filled up since it reported), and the root
must handle refusal by choosing again rather than by forcing.

**P4 — an agent's identity is bound at placement.** The attested `agent_id` the
vault authorises against derives from the signed manifest through the
supervisor's `HostRegistration`. Placement must preserve that chain. A placement
path that let an agent supply its own identity would make per-secret
`allowed_agents` worthless — see D18D section 7.2.

---

## What this spec does not decide

- **Where host profiles live.** A generic tree needs a per-agent statement of
  allowed tools, tier, and capabilities. `chief-of-staff-daemon-config` has no
  such fields. The candidates are daemon config handed down, or the signed agent
  manifest. The manifest is already inside the integrity boundary that governs
  the code it describes, which argues for it, but this is unresolved.
- **Transport between tiers.** `SupervisedOrchestratorRuntime` is stdio/RPC
  shaped (`HostRpcRequest`); whether that is the right shape for supervisor-to-
  agent traffic is open.
- **Whether the vault is in-process or its own process.** C's option (3) works
  either way.

---

## Build order

Each step is independently useful, and each is a prerequisite for the next.

1. **Generic profile-backed supervisor dispatch**, smart home demoted to an
   agent. Unblocks everything; removes the hardcoded coupling.
2. **Restart intensity bound** (R2 only — R1 and R3 already hold in the
   reconciler). A rate bound beside `restart_after_exit`, quarantining rather
   than erroring out of the per-host walk.
3. **Daemon restarts the root supervisor** (R4). Single-machine root recovery.
4. **Capacity reporting and placement** (P1–P3). Needed before more than one
   branch supervisor is useful.
5. **Terms and vault fencing** (F1–F4). Required by 3 as well as by election.
6. **Shamir custody sharing** (C1–C5). Makes promotion possible at all.
7. **Election** (E1–E5). Only when the tree spans machines.

---

## Citations

- Armstrong, *Making reliable distributed systems in the presence of software
  errors* — OTP supervision trees, restart intensity, the let-it-crash argument.
- Ongaro & Ousterhout, *In Search of an Understandable Consensus Algorithm* —
  terms, quorum, and the membership-change caveat behind E1.
- Shamir, *How to Share a Secret* — the k-of-n threshold behind C3.
- D18T-chief-of-staff-durable-epoch-activation-profile.md — the single-CAS
  fencing mechanism reused by F3.
