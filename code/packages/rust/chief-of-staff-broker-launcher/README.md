# chief-of-staff-broker-launcher

The supervisor's half of an agent broker's life (D18S S-K1, S-K7, step 6
P2.6d-2a). It holds no channel key itself.

| Step | What it does |
|---|---|
| `BrokerKeyFiles::slots_for(binding)` | Maps the binding's channels, in order, to the key files the broker gets on descriptors 3..3+n. A bound channel without its keys is refused before anything is spawned. |
| `abandon_pending_on_write_channels` | Gives back any reservation a previous broker left on the agent's write channels. Call it only once that broker is killed and reaped, and its relay joined. |
| `launch(program, binding, keys, ..)` | Checks every directory holding secrets is owner-only, opens the key files (owner-only, never read here), execs the *verified descriptor* of the broker binary, confined under `broker_plan()` and holding the keys at 3..3+n, sends Bootstrap, and checks `Ready`. Any failure kills and reaps the broker. |
| `spawn(program, binding, keys)` | `launch` up to the exec: a `PendingBroker` that has been sent nothing and is not waited for. `launch` is `spawn` plus a blocking wait. |
| `start_relay_launching(launch, .., ready_timeout, ready_cap)` | As `start_relay`, but the relay thread also runs `launch` (`spawn`), sends Bootstrap and checks `Ready`, so the caller waits neither for the secret directories, key files and binary hash (issue 22659) nor for the broker (issue 22645). The process appears in a `BrokerSlot`, which watches, kills and reaps it; ending the slot first cancels the launch. `BrokerRelay::readiness` gives the verdict; a failure ends the relay with `RelayEnd::Launch`. |
| `check_ready` | `Ready`'s public keys must be exactly the slots' public halves, in order, and each must be the key the channel definition names for this agent. |
| `start_relay` | One thread per broker. It relays each channel request, answers each callback with the daemon's `CallbackServer`, and delivers the response through a `ResponseSink`. |

## The relay's rules

- **The deadline counts only the broker's time.** Time spent serving its
  callbacks, which is the daemon's storage work, is not charged to it.
- **The binding is pinned.** Callbacks re-resolve the binding every time,
  and `PinnedBindingResolver` accepts the result only if it names the same
  pipeline and agent the broker was launched for. A rewired host's old
  broker cannot act as the new agent.
- **The relay never blocks on the broker.** Writes go through a writer
  thread it only queues to. A broker that stops reading cannot hold the
  relay; it stops answering, and the deadline ends it.
- **No request leaves the channel stuck.** After each response, and before
  the host sees it, the relay gives back any reservation the request left
  pending. If storage refuses, it tries again around later requests. When
  the relay ends for any reason, including mid-request, it makes one more
  pass.
- **Anything wrong ends the broker:** a violating callback, a missed
  deadline, a response that does not answer its request, a broken or
  out-of-order frame, an exit, or a host that is gone.

## The broker's sandbox (P2.6d-3)

`broker_plan()` grants nothing, and `chief-of-staff-linux-sandbox` enforces
it:
- Landlock: the broker can open its own image, the loader, the shared
  libraries, `/dev/null` and `/dev/urandom`. It cannot open its own key
  file by path, let alone another agent's.
- seccomp: no `socket`, no new process, no `ptrace`, no `kill`.
- Exec once, then the seal.

All it holds is its keys on 3..3+n and its two pipes.

Before each launch the launcher also checks that every directory holding
secrets is owner-only (`mode & 0o077 == 0`, owned by the daemon's user,
reached without links). Those are the key files' directories, and whatever
`BrokerKeyFiles::with_secret_directories` adds; the daemon adds the vault's.

## Platforms

`launch` runs a `BrokerProgram`, which differs by platform:

| Platform | `BrokerProgram` holds | How the broker is confined |
|---|---|---|
| Linux (P2.6d-3) | the verified broker | `chief-of-staff-linux-sandbox`, between fork and `execveat` of the hashed descriptor |
| macOS (P2.7b) | the verified broker and the verified Seatbelt shim | `chief-of-staff-macos-sandbox`: the shim, a fresh image, installs the profile and then execs the broker |
| Windows (P2.8b-2) | the verified broker, and the storage its access grants are recorded in | `chief-of-staff-windows-sandbox`: created suspended in its own `chief-of-staff-broker.<hex>` LPAC AppContainer, alone in a job, its keys as handles on the handle list, checked before its first instruction |
| elsewhere | nothing: no value can exist | no broker can be launched (S-P3) |

On every supported platform the plan is `broker_plan()`, with no
capabilities. The launch takes the same steps in the same order.

On Windows the key files pass the Windows owner-only policy instead of the
mode check. Each file is owned by the user, with a protected list that
holds one allow entry, the user's. Each directory holding secrets must
name only the user, SYSTEM and Administrators. The handles' values reach
the broker in `CHIEF_OF_STAFF_HANDLES`.

The applier adds an access entry to the broker's image, and records it in
the ledger given to `BrokerProgram::new`, so that an entry left by a crash is
removed at the next launch (issue 22162). The application builds that ledger
(`StorageGrantLedger`, one namespace of its durable storage,
`chief-of-staff/windows-grants`); the program sees no more of the storage.
Ending a broker returns an error if its entry could not be removed, and a
refused sandbox is `LaunchError::Confinement`, naming the container and the
path or namespace. To recover a corrupt record, see D18S, grant ledger.

The running broker is a `BrokerChild` on every platform: std's `Child` on
Unix, the applier's `ConfinedChild` on Windows. The supervisor holds it
to read its `id`, ask whether it `has_exited` (without reaping it), and
`end` it. So the relay and the supervisor are the same code everywhere.

## Tests

- `tests/units.rs`: slot order, missing, duplicate and cross-direction
  keys; abandon touches only write channels; the Ready check catches a
  wrong key, wrong order, a missing or extra key, an impostor, and a
  destroyed channel; the pinned resolver.
- `tests/relay.rs` plays the broker in process:
  - an honest round trip, repeated;
  - refused, each ending the relay: a violation, a missed deadline, a
    response for another request, a wrong operation, a broken frame, an
    unexpected Ready, an exit, a host that is gone, a non-channel request;
  - the deadline does not charge 400 ms of daemon time against a 300 ms
    deadline, but does charge the broker's own slowness;
  - at most one request queues behind the one in flight.
- The real broker binary, launched and relayed end to end, is tested in
  `chief-of-staff-agent-broker/tests/launched.rs`, where its binary is
  built.

```sh
cargo test -p chief-of-staff-broker-launcher
```
