# PRN14 — `brother-ql-driver`: the QL dialect as a `PrintDevice`

| Field | Value |
|---|---|
| Crate | `brother-ql-driver` |
| Layer | L4 adapter: dialect + session, offered to the `DriverRegistry` |
| Parent | [PRN00](PRN00-composable-print-stack.md). Uses [PRN02](PRN02-printer-model.md), [PRN04](PRN04-brother-ql-raster.md), [PRN05](PRN05-print-session.md), [PRN12](PRN12-print-discovery.md) |
| Status | Build, wave G (milestone 1) |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

## Purpose

[PRN04](PRN04-brother-ql-raster.md) is a pure codec with a small dependency
list; it is also used by the simulated printer (USB03). Turning it into a device
needs the session engine, a clock and a pacer. That joining step is this crate,
so the codec does not gain those dependencies.

## Dependencies and capabilities

`brother-ql-raster`, `print-session`, `printer-model` (which declares
`DriverFactory`, `LinkOpener`, `Match` and `OpenError`), `mono-clock` (the
injected clock and pacer). It does not depend on `print-discovery` or any USB
crate. Dev: `usb-host-fake`, `test-bootstrap`. `required_capabilities.json`:
`"capabilities": []` (links, clock and pacer are injected).

## API

```rust
pub struct QlDriverFactory<C: MonoClock + Clone, P: Pacer + Clone> { .. }
impl<C, P> QlDriverFactory<C, P> {
    pub fn new(dialect: Ql800, session: SessionConfig, clock: C, pacer: P) -> Self;
}
impl<C: 'static, P: 'static> DriverFactory for QlDriverFactory<C, P> { .. } // name: "brother-ql"
```

`probe` (first matching row wins; identifiers are PRN04's):

| Identity | `Match` |
|---|---|
| the vendor and product id of the storage mode | `WrongMode { hint: "turn Editor Lite off on the printer" }` |
| the vendor and product id of printer mode, or model `QL-800` | `ExactModel` |
| command set `PT-CBP` | `ByCommandSet` |
| the Brother vendor id or make | `ByFamily` |
| anything else | `No` |

`open` refuses an identity that probes `No` or `WrongMode` with
`OpenError::NotSupported`, obtains a link from the `LinkOpener`, and builds a
`Session<Ql800, ..>`; a construction failure is `OpenError::Session`. It sends
no job byte. A model that is not a QL-800 is refused later, at `start`, from the
model code in its status reply (`FailureKind::WrongModel`).

The crate adds no error type, state or byte of protocol.

## Fake

PRN12's `LinkOpener` over `usb-host-fake` with the simulated QL in both modes,
and an opener that fails with each `OpenError`.

## Properties

| ID | Property | Mutant it kills |
|---|---|---|
| BQ-P1 | the storage-mode identity probes `WrongMode` and `open` never asks for a link | matches on vendor id before mode |
| BQ-P2 | an opener error is returned unchanged | maps every failure to `NotSupported` |
| BQ-P3 | `open` writes no job byte | sends a test page |

## Test plan, fuzz, hostile, proofs, coverage

The `probe` table exhaustively over its rows; open and print one page on the
simulated printer. E4: identities from bytes into `probe` (10,000 iterations,
4 KiB, 1 MiB). Hostile: empty identity, 32 command sets, identity with USB ids
of another vendor and model `QL-800`. Proofs: none (`not-yet-provable`:
composition). Coverage 95%.
