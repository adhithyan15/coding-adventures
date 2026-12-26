# credential-store

Atomic records on raw flash: the **rotating store** of
[RAD02 section 6.4](../../../specs/RAD02-radio-chip-ports.md), for credentials
and the counters that travel with them. A power cut at any step leaves the old
record or the new one, never neither and never a mix.

The GitHub issue ([#23388](https://github.com/adhithyan15/coding-adventures/issues/23388))
says "two slots". The rule that was specified needs at least three (four with a
fallback, five for counters); the crate keeps the issue's name.

## Where it sits

```text
 PRV00 adapters, radio stacks     (owners of credentials and counters)
          |
 credential-store                 this crate: the rule, no_std, no alloc
          |
 FlashRegion                      injected by the caller; defined here
          |
 a chip adapter, or FakeFlash
```

The crate holds no authority of its own: `required_capabilities.json` is empty.
Time is `mono_clock::Wait`, passed through to every flash call.

## Usage

```rust
use credential_store::fake::FakeFlash;
use credential_store::{Config, Opened, RotatingStore, Written};
use mono_clock::Wait;

# fn main() -> Result<(), credential_store::ConfigError> {
let mut flash = FakeFlash::small(3);
let config = Config {
    slots: 3,
    blocks_per_slot: 1,
    kind: 1,
    payload_max: 32,
    keep_fallback: false,
};
let mut work = [0u8; 128];
let mut store = RotatingStore::new(&mut flash, config, &mut work)?;

// A blank region is never mistaken for an empty record.
assert_eq!(store.open(Wait::NoWait), Opened::Unformatted);
store.format(Wait::NoWait).unwrap();
assert_eq!(store.write(b"passphrase", Wait::NoWait), Ok(Written::Committed { sealed: true }));

match store.open(Wait::NoWait) {
    Opened::Current { record, report } => {
        assert_eq!(record, b"passphrase");
        assert!(report.sealed && !report.recovered);
    }
    other => panic!("{other:?}"),
}
# Ok(())
# }
```

## What is in it

| Item | For |
|---|---|
| `RotatingStore` | open (with recovery), write, reset, format, forced reset |
| `wipe::wipe` | the owner of a wipe request: bounded attempts, done only on a sealed write, otherwise `NotWiped` |
| `attempts::open_attempts` | attempt counts: charge a recovered record before the store is open |
| `counter::CounterRegion` | frame counters: a ceiling raised by `R` at every open; no reset path |
| `replay::ReplayStore` | replay ceilings per sender and key; admission and retirement; no reset path |
| `provision` (feature `provisioning`) | erase, format, first write; for a tool, never firmware |
| `fake::FakeFlash`, `conformance` (feature `fake`) | fault-injecting flash; checks a port must pass |

The replay table matches an entry on the sender and the key's **check value**,
not on the key identifier. This is stricter than going by the identifier: a new
key that reuses one inherits no old entry, and the same key under a new one
gets no fresh window. RAD02 6.4.11 names the identifier and the check value in
an entry's identity, and requires a recorded check value to reuse its entries;
comparing the check value alone does that.

A slot needs room for the payload, two marks and at least 16 BUSY pairs.
`Config::workspace_len` says how large the caller's buffer must be.

Cargo features are unified across a build: a firmware image must make sure
nothing in its dependency graph turns `provisioning` on.

## Wiping a store

A forced reset that finds every BUSY pair spent can put no mark on the record
it is wiping. If the power goes during it, the next open may say
`sealed: true` while remains of a record are still at rest
([RAD02 6.4.6](../../../specs/RAD02-radio-chip-ports.md#646-write-reset-format-and-forced-reset)).
So a wipe is finished by one thing only, a write that returns
`Committed { sealed: true }`, and `wipe::wipe` repeats until it sees one or
its attempts run out. Do not call `forced_reset` and read the result of a
later `open` as proof.

The caller owns the part the store cannot: record the request durably (not in
this store) before calling `wipe`, clear it only after `Ok`, and call `wipe`
again at boot for a request still on record. With nowhere to record it, say
"not wiped" until `Ok`, and tell the requester to ask again after a power cut.

## What the answers promise

* **Floor** (RAD02 6.4.10): no record older than the last one returned with
  `sealed: true` comes back (with a fallback, at most the one a write older,
  reported `recovered: true`). An answer with `sealed: false` sets no floor.
  A `sealed: true` from an open during an unfinished forced reset sets none
  either.
* **Fallback** (RAD02 6.4.7): it is the source of the top record, kept as it
  is and never read as a second copy while the top is valid. After a scrub it
  may be the damaged slot, and may stop reading; the next open then scrubs
  again. "One write old" is promised from the first sealed write after an
  open, so a caller that depends on the fallback writes once after
  `recovered: true`.

## Evidence

All of it is on the fake. **Nothing here has been run on hardware**, and the
guarantees rest on the flash assumptions F1 to F7 of RAD02 6.4.1.

* `src/tests/explorer.rs` runs the real store through every cut point, every
  distinguishable reading of torn and part-erased cells (two reads that differ
  included) and, within a budget, media faults: lost records, unreadable and
  stuck blocks, failing, timing out, vanishing and ignored calls. Each search
  asserts a floor on the states visited. Tests that explore are ignored in
  debug builds and run in release.
* `src/tests/rules.rs`: RS-P1 to RS-P42, each with a `cfg(test)` mutant that
  must make it fail. RS-P24 is a `compile_fail` doc test.
* `src/tests/faults.rs`: RS-F1 to RS-F34.
* `tests/fuzz_targets.rs`: 12,000 seeded damaged images.
* `tests/errors.rs` and `tests/conformance.rs`: each typed error of the public
  API provoked, and a flawed port found by each conformance check.
* Coverage (nightly `cargo llvm-cov --branch --release`, 2026-12-26): lines
  98.3%, branches 95.5% of the test build.
* `tests/no_test_hooks.rs`: no feature set compiles a mutant in.

Explorer slots hold two BUSY pairs rather than sixteen, so that spending them
all is reachable.

The rule was first checked while drafting by a small model in Python. That
model is design evidence held with the specification work and is not part of
this crate; the explorer checks the code instead of a copy of the rule.

## Running the long searches

Bounds are (power cuts, opens, writes, media faults), over three slots without
a fallback and four with one. `BUILD` runs the release tests and the searches
that take a few minutes. The other two are run **by hand, before changing
`store.rs`**:

```sh
cargo test --release -p credential-store --lib -- --ignored \
    full_store_media_faults full_store_two_cuts_two_faults
```

| Search | Bounds | Last run | Result |
|---|---|---|---|
| `full_store_media_faults` | (3, 5, 2, 1) | 2026-12-26 | pass; at least 500,000 and 2,000,000 states |
| `full_store_two_cuts_two_faults` | (2, 4, 1, 2) | 2026-12-26 | pass; at least 118,000 and 470,000 states |

Run together on two threads they took about 18 minutes.

Two cuts with two faults at five opens and two writes did not finish in half
an hour and is not checked.
