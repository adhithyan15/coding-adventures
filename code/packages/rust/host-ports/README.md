# host-ports

The six things a platform supplies so the shared print-stack core can run on it
(spec PRN32 section 5). A new platform implements these and nothing else.

## Where it sits

Layer L1: above `effect-machine`, `device-link`, `mono-clock` and
`device-capabilities`; below the job engine, print claims and the service
client. It depends on **no driver**: the raw fact types (`UsbFacts`,
`Interface`) are defined here, and drivers interpret them.

| # | Port | Traits | Fake | Conformance |
|---|------|--------|------|-------------|
| 1 | bytes | `ByteLink`, `Connector` (from `device-link`) | `MemoryLink`, `FakeLink`, `FakeConnector` | `byte_link`, `connector` |
| 2 | HTTP | `HttpTransport` | `FakeHttp` | `http` |
| 3 | secrets | `SecretStore` | `FakeSecrets` | `secret_store` |
| 4 | journal | `JournalStore` | `FakeJournal` | `journal_store` |
| 5 | time, random | `Clock`, `Pacer`, `WallClock`, `Entropy` | `FakeClock`, `FakeWallClock`, `FakeEntropy` | `clock`, `wall_clock`, `entropy` |
| 6 | hardware | `HardwareFacts` | `FakeFacts` | `hardware_facts` |

`effect` holds the same calls as data (`PortRequest`, `PortResult`) for hosts
that cannot block, and `effect::run_blocking` for hosts that can.

## Features

* `fake`: the faulty in-memory implementations.
* `conformance`: the suites. A real adapter adds this crate with it in
  `[dev-dependencies]` and calls the suite for its port. The secret and journal
  suites overwrite what is stored, so give them a scratch store.

## Secrets and serial numbers

`Debug` hides `Secret`, random bytes, HTTP headers and bodies, URL queries and
`user:password@`, and `DeviceIdBytes` (the IEEE 1284 device ID, which may carry
a serial number). `expose()` is the only raw accessor for the last one.
`UsbFacts` hides the device ID, shows the status reply as a byte count and
scrubs the declared serial from the manufacturer and product names. The public fields
themselves are raw: format the whole value, never one field. A serial that
appears only in a name, under no serial key, cannot be recognised.

## Conformance for a real adapter

`byte_link` needs a `Peer`: the harness's handle on the device's end (the other
side of a pseudo-terminal or loopback socket). Bytes must arrive both ways. The
HTTP suite needs a server with the paths listed on `conformance::http`. The
suites are only as good as their controls: `tests/negative_controls.rs` breaks
an adapter once for every entry of `conformance::RULES` and fails if a rule is
not caught. `Disconnected` cannot be provoked from outside, so "a dead link
stays dead" is the adapter's own test (HP-P1 covers the fake).

## Properties

All are **sampled** (seeded random scripts); none is a proof. Each fails for the
mutant beside it (`tests/properties.rs`).

| ID | Property | Mutant |
|---|---|---|
| HP-P1 | after `Disconnected` or `Closed` a link never works again | replaces the dead link |
| HP-P2 | `Debug` of USB facts and the effect types never shows the serial, in the ID, names or status | prints the exposed bytes |
| HP-P3 | after any fault and a restart the journal is old or new (an append may keep a prefix) | replace in two steps |
| HP-P4 | no HTTP reply exceeds `max_response` | ignores the limit |
| HP-P5 | connection epochs strictly increase | restarts after a failure |

No formal (E5) evidence: these are contracts over caller-supplied adapters.

## Fault matrix

`tests/faults.rs` injects each row, checks how the caller sees it, and checks
recovery.

| Port | Faults | Recovery |
|---|---|---|
| bytes | every `LinkError`, short write, unplug at any byte, reply garbage, truncated, duplicated, reordered, late, endless | next call, or a new connection after `Disconnected`/`Closed` |
| connector | every `ConnectError`, swapped device | next attempt |
| HTTP | every error with and without the server acting, any status, cut, oversized, non-JSON, duplicate, slow | next request |
| secrets | every error, lost, acknowledged but not kept | save again, read back |
| journal | every error, torn tail, crash between records, half `replace`, newer version | reboot, replay |
| time, random | stalled clock, wall clock unset/wrong/back, no entropy | resume, correct, retry |
| hardware | every `FactsError`, device vanishes | next call, replug |

Hostile inputs are in `tests/hostile.rs`; `tests/fuzz_targets.rs` drives random
port calls under faults (100,000 cases in release, 10,000 in debug).

## Usage

```rust
use host_ports::fake::{FakeJournal, JournalEffect, JournalOp};
use host_ports::{JournalError, JournalStore};

let mut log = FakeJournal::new();
log.inject(JournalOp::Append, JournalEffect::Fail(JournalError::Full));
assert_eq!(log.append(b"record\n"), Err(JournalError::Full));
assert_eq!(log.append(b"record\n"), Ok(()));
assert_eq!(log.durable(), b"record\n");
```
