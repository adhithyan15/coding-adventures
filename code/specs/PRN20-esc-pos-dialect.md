# PRN20 — `esc-pos`: the ESC/POS receipt printer dialect

| Field | Value |
|---|---|
| Crate | `esc-pos` |
| Layer | L4, implements [PRN03](PRN03-printer-dialect.md) |
| Parent | [PRN00](PRN00-composable-print-stack.md) |
| Status | **Specified only.** A paper check of PRN02/PRN03/PRN05; no hardware |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

Byte values follow Epson's public ESC/POS command reference. Clone printers
implement subsets; every value here is unverified until tried on a device.

## Dependencies and capabilities

`printer-dialect`, `printer-model`, `print-media`, `print-raster`. Dev:
`test-bootstrap`. `"capabilities": []`.

## Mapping

| Need | ESC/POS |
|---|---|
| initialise | `ESC @` (`1B 40`), job preamble |
| raster | `GS v 0 m xL xH yL yH data`, in bands of at most 255 rows, 1 = black |
| feed, cut | `ESC d n`; `GS V` in epilogue |
| real-time status | `DLE EOT n` (`10 04 01..04`): printer, offline cause, error cause, paper; **one byte each, unlabelled** |
| automatic status | `GS a n` (`1D 61 n`): unsolicited 4-byte blocks |
| completion | none for printing. `GS r 1` after the data is answered only once earlier commands are processed; some models offer a process-id response (`GS ( H`) |
| media | continuous roll, typically 58 mm or 80 mm, 203 or 180 dpi |

```rust
pub struct EscPos { pub profile: Profile }  // head dots, dpi, has_cutter, status: None | RealTime | Automatic, has_process_id
pub enum EscPosFrame { RealTime { query: u8, bits: u8 }, Automatic([u8; 4]), ProcessId(u32), Flow(u8) }
pub enum EscPosError { UnexpectedByte, ShortAutomatic }
```

`StatusModel`: `unsolicited` when automatic status is on; `poll_idle` and
`poll_busy` true with real-time status; `completion` = `Reported` only with
`has_process_id`, else `None` (so jobs end `Sent` and await confirmation);
`page_flow: Stream`. A write-only serial model has neither poll.

## Paper check against the traits

| Point | Result |
|---|---|
| Replies are one unlabelled byte | **forced** `status_request(&mut self, ..)` to remember the query, `reset_framing` to drop it, and one query outstanding at a time |
| Automatic status shares the pipe | framing tells them apart by fixed bits; `frame_status(&mut self)` accumulates the 4 bytes |
| Status needs four queries | `status_request` rotates through them; `interpret` returns the accumulated status, so preflight reads until all four are seen: **preflight loops `status_request` until the dialect returns `None`** (PRN05 step 3) |
| Must enable automatic status | **forced** `connect_bytes` |
| Real-time commands are recognised even inside raster data | the encoder sends `GS ( D` to disable them where supported, else reports `poll_busy: false`; queries only at `Command` boundaries (**forced** `Boundary`) |
| Paper out mid-job, printer resumes after reload | **forced** `Verdict::Hold` and `Doubt::HeldByDevice` |
| No completion signal | `Sent`, never `Printed`; PRN09 awaits confirmation |
| Copies | the session repeats pages |

PRN05 amendment from this check: step 3 of preflight is "repeat query and reply
while `status_request` returns a query, at most 8 times".

## Properties, fuzz, hostile, fake, coverage (when built)

| ID | Property | Mutant it kills |
|---|---|---|
| EP-P1 | a decoder reassembles bands into the input raster | wrong `xL xH` order |
| EP-P2 | each real-time reply is attributed to its query under any chunking | attributes by arrival order after a lost reply without reset |
| EP-P3 | no query is inserted inside a `GS v 0` payload | `Command` boundary per chunk |

DI-P1..P5. Fuzz: framing, 10,000 iterations, 4 KiB, 1 MiB. Hostile: all 256
status bytes, truncated automatic blocks, image data containing `10 04`. Proof
candidate: status byte decoding (exhaustive). Fake: a simulated receipt printer
in the fake host with paper-out, cover and offline injection. Coverage 95%.
