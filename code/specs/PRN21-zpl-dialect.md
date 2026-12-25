# PRN21 — `zpl`: the ZPL II label printer dialect

| Field | Value |
|---|---|
| Crate | `zpl` |
| Layer | L4, implements [PRN03](PRN03-printer-dialect.md) |
| Parent | [PRN00](PRN00-composable-print-stack.md) |
| Status | **Specified only.** A paper check of PRN02/PRN03/PRN05; no hardware |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

Commands follow Zebra's public ZPL II programming guide; all unverified.

## Dependencies and capabilities

`printer-dialect`, `printer-model`, `print-media`, `print-raster`. Dev:
`test-bootstrap`. `"capabilities": []`.

## Mapping

| Need | ZPL |
|---|---|
| label framing | `^XA` ... `^XZ` |
| raster | `^FO0,0^GFA,total,total,row_bytes,<hex>` (ASCII hex, 1 = black), one `^XA` block per page |
| quantity | `^PQ n` is possible; not used, so that pages stay countable |
| status | `~HS` (host status): three `STX ... ETX CR LF` strings with paper out, pause, buffer full, head open, ribbon out, labels remaining, formats in buffer |
| identification | `~HI` |
| completion | none by default; inferred from "nothing buffered and nothing remaining" |
| transport | USB printer class, serial, or TCP 9100 |
| media | die-cut and continuous, 203/300/600 dpi |

```rust
pub struct Zpl { pub profile: Profile }           // dpi, head dots, has_cutter
pub enum ZplFrame { HostStatus { line: u8, fields: ZplFields } }
pub enum ZplError { MissingStx, BadFieldCount, BadNumber, TooLong }
```

`StatusModel { unsolicited: false, poll_idle: true, poll_busy: true,
completion: InferredFromIdle, page_flow: Stream }`. `capabilities` offers
`Raster(Mono1)` now; `Native` (printer-rendered fonts and barcodes such as
`^BC`, `^BE`, `^BQ`) later.

## Paper check against the traits

| Point | Result |
|---|---|
| Variable-length, three-line reply | `frame_status` with `consumed`; partial lines return "need more"; `interpret` accumulates the three lines |
| Completion is only inferred | `Verdict::{Busy, Idle}` and the session's confirmation count; outcome `Sent`, so PRN09 still awaits confirmation |
| Idle right after sending can precede parsing | the settle time in PRN05 `InferredFromIdle`; harmless for reliability because `Sent` is not done |
| Paper out or head open keeps the format and resumes | `Verdict::Hold`; reporting `Failed` here would duplicate the label on retry |
| A query during `^GF` data is taken as data | queries only after `^XZ` (`PageEnd`) or between commands (`Boundary`) |
| Hex doubles the size | streaming encoder emits any chunk size; no whole-job buffer |
| TCP 9100 | only the link changes; `Delivery::Buffered` means a successful write proves little, and the outcome is already not `Printed` |

No further trait change.

## Properties, fuzz, hostile, fake, coverage (when built)

| ID | Property | Mutant it kills |
|---|---|---|
| ZP-P1 | decoding the hex of `^GF` yields the input raster | nibble order swapped |
| ZP-P2 | `total` and `row_bytes` match the data | counts hex characters |
| ZP-P3 | `~HS` parsing is chunking-independent | resets on each read |

DI-P1..P5. No content byte can terminate the command stream, because raster is
hex. Fuzz: `~HS` parser, 10,000 iterations, 4 KiB, 1 MiB. Hostile: missing
`ETX`, 64 KiB fields, non-digits. Proofs: nibble encoding (exhaustive). Fake:
simulated label printer on `MemoryLink` with hold and resume. Coverage 95%.
