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
| 5 | any call past its deadline | not started, or in doubt | the next call |
| time, random | `Clock`, `Pacer`, `WallClock`, `Entropy` | `FakeClock`, `FakeWallClock`, `FakeEntropy` | `clock`, `wall_clock`, `entropy` |
| 6 | hardware | `HardwareFacts` | `FakeFacts` | `hardware_facts` |

`effect` holds the same calls as data (`PortRequest`, `PortResult`) for hosts
that cannot block, and `effect::run_blocking` for hosts that can.

## Features

* `fake`: the faulty in-memory implementations.
* `conformance`: the suites. A real adapter adds this crate with it in
  `[dev-dependencies]` and calls the suite for its port. The secret and journal
  suites overwrite what is stored, so give them a scratch store.

## Device text, secrets and serial numbers

A device writes its own strings, so they are treated as hostile:

| field of `UsbFacts` | type | `{:?}` shows |
|---|---|---|
| `manufacturer`, `name` | `BoundedText`: at most 128 bytes, control and direction characters removed | nothing |
| `device_id` | `DeviceIdBytes`: cut at `MAX_DEVICE_ID_ANSWER` | `***` |
| `status` | `StatusBytes`: cut at `MAX_STATUS_BYTES` | a byte count |

`shown_manufacturer()` and `shown_name()` give a name to show a person,
or `None` when it may identify the unit: `device_identity::admit_name` decides,
with or without a device ID. A short or word-like serial the ID does not
declare cannot be recognised, so these are not for logs.

A serial may be split between the two names, so when the manufacturer and the
name read as one would be withheld, neither is shown. This is eager: two
harmless names whose digits add up are lost too. **Limit:** fragments that are
not serial-shaped even together (and match nothing the ID declares), put the
other way round, or spread over other fields, are not caught.
`expose_with_serial()` is the one escape hatch to the raw bytes, for a driver
that parses them; what it returns is never logged or stored.

`Debug` also hides `Secret`, random bytes, HTTP headers and bodies, everything of a
URL but `scheme://host[:port]` (`<url>` when even that is unclear, and `<host>`
for a host name that device-identity would withhold, which covers each label:
printers often name themselves after their serials; also for twelve hex digits
in a row, a MAC address, and for IPv6 addresses built from one, link-local
among them, compatibility forms of the digits counting as plain ones; other IP
addresses stay; a port that is not a `u16` makes it `<url>`), and shows the
bytes of port writes, reads and the journal only as counts. **Limit:** half a
MAC, as in a name like `NPI1A2B3C`, is not recognised.

## Deadlines and lapsed calls

`PortRequest` is an `effect_machine::Timed` effect. `run_blocking` never
performs an expired request, and a call that returns late reaches the machine
as `Lapsed::InDoubt`, not as a result. Nothing is repeated unless the machine
asks; a machine does not ask on its own for a call that may have happened. A
late `Connect` leaves its link open, for the machine to close. A shell that
calls `Ports::perform` itself has to keep the deadlines itself.

## Conformance for a real adapter

`byte_link` needs a `Peer`: the harness's handle on the device's end (the other
side of a pseudo-terminal or loopback socket). Bytes must arrive both ways. The
HTTP suite needs a server with the paths listed on `conformance::http`. The
suites are only as good as their controls: `tests/negative_controls.rs` breaks
an adapter once for every entry of `conformance::RULES` and fails if a rule is
not caught. `Disconnected` cannot be provoked from outside, so "a dead link
stays dead" is the adapter's own test (HP-P1 covers the fake).

## Properties

All are **sampled**; none is a proof. Each passes as built and fails with one
defect switched on (`src/property_tests.rs`). The switches exist under
`cfg(test)` only, which `tests/no_test_hooks.rs` checks.

| ID | Property | Defect |
|---|---|---|
| HP-P1 | after `Disconnected` or `Closed` a link never works again | forgets to kill it |
| HP-P2 | `Debug` of USB facts and port calls and results never shows device bytes or the serial | prints the bytes |
| HP-P3 | after any fault and a restart the journal is old or new (an append may keep a prefix) | replaces in place |
| HP-P4 | no HTTP reply exceeds `max_response` | ignores the limit |
| HP-P5 | connection epochs strictly increase | counts again after a failure |
| HP-P6 | random requests above `MAX_RANDOM` are refused | forgets the limit |
| HP-P7 | an expired call is not made; a late one is in doubt and not repeated | requests have no deadline |
| HP-P8 | a shown URL is at most `scheme://host[:port]` | keeps the user information |
| HP-P9 | a shown name never identifies the declared serial | does not look |
| HP-P10 | bytes kept from a device are bounded | keeps all |

No formal (E5) evidence and no VER01 report: these are contracts over
caller-supplied adapters.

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
| any call past its deadline | not started, or in doubt | the next call |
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
