# network-join

Joining a network as a sequence of typed stages (PRV00 section 9): scan,
associate, key handshake, address, gateway, DNS and reachability. `no_std`, no
allocation, no authority: the radio, the IP stack and the clock are injected.

```text
 provisioning machine
        |  NetworkJoin                       the port of PRV00 section 9
     Joiner                                  stages, limits, security floor
      /     \
StationPort  AddressPort       MonoClock     injected; fakes provided
```

## Use

```rust
use coding_adventures_network_join::fake::{Access, FakeAddress, FakeStation};
use coding_adventures_network_join::*;
use mono_clock::{MonoClock, SimClock, Wait};

let clock = SimClock::new();
let station = FakeStation::new(clock.clone()); // sees no network
let mut join = Joiner::new(station, FakeAddress::new(clock.clone()), clock.clone());

let wanted = Credentials::new(b"lab", Security::Wpa2Personal, b"correct horse", false)?;
join.begin(&wanted, Checks::GATEWAY)?;
let failure = loop {
    match join.next_event(Wait::NoWait)? {
        Some(JoinEvent::Failed(failure)) => break failure,
        _ => clock.advance(core::time::Duration::from_millis(10)),
    }
};
assert_eq!(failure.error, ErrorCode::Network(NetworkError::NetworkNotFound));
# Ok::<(), JoinError>(())
```

## Behaviour

| | |
|---|---|
| Results | each accepted `begin` ends in one `Joined` or `Failed`, each `restore` in one `Restored` or `RestoreFailed`, each `recheck` in one `Rechecked`; also when the radio is replaced under it |
| Recheck | before a commit (PRV-P41): the address and each required check are tested again while the link holds. A failure or silence is `Err` and takes the link down |
| Time | a deadline is judged before any answer is read; a candidate's whole join is bounded by 75 s, so a jump forward only expires things |
| Blocking | only a port expected to speak may block; while both may, the stack blocks at most 100 ms and the radio not at all. Idle, nothing blocks: the caller paces |
| Letting go | if the radio will not leave, or the stack will not release its address, the request is refused (`RadioFault`, `Internal`), nothing new is joined, and what was waiting or in progress goes on |
| When it cannot go on | if the radio has ended, or the address was released before the radio refused to leave, a candidate fails or the joined network is lost as `RadioFault`; a committed restore is kept |
| Security floor | unknown, weaker than asked, or WPA3 without protected management frames: left before any address step |
| Limits | scan 15 s; stages 15, 10, 20, 5, 10, 10 s; restore 30 s |
| Retries | a `Busy` port call: 3 tries, 100 ms apart. A candidate is never joined twice |
| Restore | after a failure or a later loss, retried after 5, 10, 20 ... 300 s until something else is asked |
| Checks | a failed required check fails the join; an unrequired one is a warning |
| Radio reset | `RadioFault`; every call fails until `replace_station`. A candidate fails; a committed restore is retried on the new radio |
| Bounds | 64 scan entries, 8 unread events, 64 events read from a port per call |

The caller must keep calling `next_event`: nothing happens otherwise. It must
also pace those calls while the joiner is idle or waiting to restore: no port is
expected to speak then, so `next_event` returns at once whatever `wait` says,
and a bare loop would spin. A clock
that stops stops every limit; detecting that belongs to the caller (PRV-P42).

## Numbers

Errors, stages, warnings, confidence, scan states, scan security and network
states carry PRV00 section 20's values.

## The lower ports are provisional

`StationPort` is RAD02's `WifiStation` cut down, plus an optional `Associated`
event; the RAD02 crates do not exist. `AddressPort` has no specification. Both
require that nothing from before `leave` or `release` is delivered after it.

## Choices PRV00 does not settle

- A failed gateway, DNS or reachability check that was not required is
  `NoInternet`, or `CaptivePortalSuspected`; there is no warning of its own for
  a missing gateway or resolver.
- A silent gateway, resolver or far end is `NoGateway`, `DnsFailed` or
  `Unreachable`, not `Timeout(stage)`; a silent address step is
  `AddressTimeout`.
- A lost address after joining is `AddressTimeout`. A regressed check that was
  not required is ignored.
- `Internal` is the error for a failing IP stack.
- `WeakSignal` as a warning is decided by the radio driver.
- The first restore back-off is 5 s.
- Section 9 has no call to check again at `Commit`; `recheck` and `Rechecked`
  are added to the port for PRV-P41. The machine must call it and commit only
  on `Ok`.
- A jump or gap longer than a whole limit is `Timeout(stage)`, at any stage.

## Not included

No adapter for a real radio, IP stack or operating system, so no conformance
suite has run against one. No run on the simulated air. Nothing has been tried
on hardware. That no driver or system keeps a credential (PRV-P21) is a duty of
an adapter and is not checked here. The fake is compiled into the library; it
holds no authority.

## Tests

Fault matrix (inject, assert, recover) in `src/scenario_tests.rs`; numbered
properties, each with a defect that must falsify it, and bounded fuzzing in
`src/property_tests.rs`.

```sh
cargo test -p coding_adventures_network_join
```
