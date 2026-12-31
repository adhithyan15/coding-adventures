# chief-of-staff-process-supervisor

`chief-of-staff-process-supervisor` is the concrete OS-process authority for
D18 Chief hosts. It re-verifies a registered signed package for each spawn, owns and reaps the child, bootstraps a fresh UUID-v7 secure channel,
delivers the exact relevant public package trust over that authenticated channel,
obtains launch bindings from an injected manifest-blind pipeline authority, and
reports readiness and heartbeat only after the child receives both inputs and
independently verifies the package with that trust.
The single configured host executable receives a final reserved
`--package-runtime deno|skill` pair derived from that verified package snapshot,
giving the production host a fail-closed runtime-dispatch seam without ambient
environment or registry input.

The same authenticated session now carries the host data plane. Child-side
helpers serialize bounded channel receive/publish/acknowledge, provider-neutral
text completion, installed model-tool catalog discovery, tool-aware completion,
and separate model-tool execution exchanges. When a dispatcher is injected, the supervisor automatically
reauthorizes and answers each request before processing the next record. A manual
composition may instead retain one authenticated request per host until its
service adapter answers through `respond_data_plane`. Both paths preserve exact
correlation across real cross-platform process pipes without adding an
unauthenticated side channel or exposing payloads to the orchestration core.
If graceful termination arrives while the child is blocked on an exchange, the
child helper returns a distinct termination condition so a concrete host can exit
successfully instead of misclassifying shutdown as a protocol failure.

Every host has its own request budget (D18S S-K5): a token bucket, by
default a burst of 128 requests refilled at 64 a second on the injected
monotonic clock. A request over budget is answered at once with
`Failed { Unavailable }`, which hosts already treat as "idle, retry later".
It is never queued or dispatched. `with_request_budget` sets the budget, and
`rate_limited_requests` reports how many of a host's requests were refused.

Every frame a host sends, heartbeats and refused requests included, is also
charged to a frame budget, by default 256 at once and 128 a second, so a
hostile host cannot keep a core busy. A frame over it is not refused: the
host's pump waits for a token before decrypting it, the pipe fills and the
host's own write blocks. `with_frame_budget` sets the budget. The waiting is
done by the `Pacer` that `ProcessHostSupervisor::new` requires beside the clock
(`ThreadPacer` is the real one, for an application boundary to build), and
`paced_frames` reports how many of a host's frames waited. The budget counts
frames, not bytes.

Neither `start` nor `stop` waits for a host, because the daemon calls them
while holding its control-plane lock (issue 22138). `start` returns with the
host `Starting`.

Nor does the first `start` read the package (issue 22681). It hands the
verification to a preparation thread and returns; no process exists yet, and
`is_preparing` says so. A later `start` commits the launch: it reads the
bindings, checks for a live broker and spawns, under the caller's lock.
`inspect` never commits, and `stop` withdraws the request before anything is
spawned. The service reconciler makes that later call for every host it still
wants; a caller without it must do the same. A verification failure is
returned by the committing `start`. `with_launch_gate` injects a gate that can
only delay or refuse (tests stall a verification, or fail a launch late, with
it).

At most four packages are verified at once
(`with_max_concurrent_verifications`); other hosts wait, still preparing,
oldest first. A verification that never returns (a FIFO, a dead mount) keeps
its slot, and its host name cannot be started again until the daemon restarts.
Remove the cause, then restart.

Once spawned, its pump does the secure bootstrap, and a launch that fails
is returned by `inspect` (`launch_failed` then says so). `stop` returns with it
`Stopping`; a later `inspect` reaps it, or kills it once the graceful-stop
timeout has passed. So keep calling `inspect` (the reconcile tick does) until
the host is `Running` or `Exited`. Dropping the supervisor kills and reaps
every host at once.

When a host is ended for cause, the call that noticed it returns that error
once: `inspect`, `start` or the data-plane calls. The causes are a framing
or control error (the bootstrap's included), a full write queue, or a host
still `Starting` past the bootstrap timeout. The host is already `Exited` by then. The next `start`
spawns a fresh instance. Ending a host also kills its process group, which
it leads. The kill always runs before the host is reaped.

Its keyring and X3DH identity are shared through owned `Arc` handles, and its
session source is `Send`, so the complete supervisor can move with the daemon's
threaded control plane without copying secret key material.

The crate implements the dependency-light service reconciler's
`HostSupervisor` interface. It deliberately leaves durable restart policy,
scheduling, backoff, and registry updates to the reconciler and runnable
orchestrator. The production storage-backed provider revalidates exact host
registration, immutable pipeline channel claims, active topology, and directional
membership before every spawn. A fail-closed provider remains available to
compositions that intentionally have no durable pipeline wiring.
Channel endpoint and LLM service implementations remain injected behind
`chief-of-staff-host-data-plane` rather than entering this process-authority crate.

### Host-request pump (D18R)

Each running host has a `host-pump` thread that reads its records, applies the
request budget and hands requests to the broker relay or the dispatch worker,
so a request is served as soon as it arrives rather than at the next reconcile
tick. `inspect` only reports state. While a request is in flight the host is
reported alive (it is blocked on the supervisor and cannot heartbeat), so a
slow completion does not make a healthy host stale. That lasts at most
`max_in_flight` (`with_max_in_flight`, 15 minutes by default) from the
request's arrival; after it the host ages like a silent one, so a wedged
dispatch cannot keep it "running" for good. The pump ends with its
host; `running_host_pumps()` counts live ones.

### Per-agent channel brokers (D18S P2.6d-2b)

`with_channel_brokers(ChannelBrokers)` gives every agent with bound channels
its own broker process. It is opt-in; without it, channel requests go to the
dispatcher or the manual adapter API.

`refusing_unbrokered_channels()` (P2.6d-2c) makes a host bound to any
channel fail to launch, with `ChannelsNeedBroker`, unless brokers are
configured. The orchestrator always sets it, because the daemon serves no
channel operation itself.

A broker that misses its ready deadline (its ready timeout, capped by the
host's bootstrap timeout), sends a wrong `Ready` or exits is a launch failure:
a later `inspect` returns `BrokerLaunch`, `launch_failed` says so, and both
processes are killed and reaped. That includes a broker that cannot be started
and reservations that cannot be abandoned. Only a bound channel with no key
declared fails `start` itself.

```text
start(host)           verify the package on a thread, return
start(host) again     once the verdict is in, under the caller's lock:
  ├─ bindings         read now, not when the launch was asked for
  ├─ BrokerBusy?      an old relay for this agent, or for a channel it writes,
  │                   has not finished: retry later
  ├─ spawn host       its Receive/Publish/Acknowledge go to the broker's relay
  └─ start relay      and return: nothing above waits for either process
later, off the caller's thread
  relay thread        abandon_pending (no old broker can commit now)
                      spawn broker: verified binary, keys on 3..3+n
                      Bootstrap ─▶ Ready, checked
  host pump           waits for that verdict, then offers the host its channel

host ends   ─▶ broker killed, reaped, relay stopped
broker ends ─▶ host ended (inspect returns ProcessSupervisorError::Broker once)
```

Non-channel requests (completions, tool calls) go to the host's own
dispatch worker in the same way (P2.6d-4), so one slow request never holds
the supervisor's thread, which every host shares.

The broker's relay thread answers the host itself, through the shared
`HostLink`. That way a channel operation does not wait for the next refresh.
Encrypting and queueing a response happen under one lock, so frames reach
the host in the order the secure channel numbered them.

`is_active(name)` refreshes the instance, if any, and says whether it has yet to
be reaped. A corrupt-record repair waits for `false` (D18R R2d).

## Validation

```sh
cargo test -p chief-of-staff-process-supervisor -- --nocapture
cargo clippy -p chief-of-staff-process-supervisor --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc -p chief-of-staff-process-supervisor --no-deps
```
