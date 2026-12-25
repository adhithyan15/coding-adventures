# PRN22 — `pwg-raster` and `ipp-print-driver`: driverless office printers

| Field | Value |
|---|---|
| Crates | `pwg-raster`, `ipp-print-driver` |
| Layer | L4; the driver implements [PRN02](PRN02-printer-model.md) `PrintDevice` directly |
| Parent | [PRN00](PRN00-composable-print-stack.md) |
| Status | **Specified only**, lower priority than labels. A paper check of `PrintDevice` |
| `no_std` | `pwg-raster`: `no_std + alloc`; `ipp-print-driver`: `no_std + alloc` over injected HTTP |

Sources: RFC 8010/8011 (IPP), PWG 5102.4 (PWG Raster), IPP Everywhere (PWG
5100.14).

## `pwg-raster`

Encoder (and decoder for the fake) for `image/pwg-raster`: the `RaS2` sync word,
then per page a 1796-byte header and line-repeat plus PackBits-style run
compression. `Mono1` (black), `Gray8` (sgray), `Rgb8` (srgb). Streams from a
`RowSource`; one line of carry. Dependencies: `print-raster`, `print-media`.

## `ipp-print-driver`

Dependencies: `printer-model`, `print-media`, `print-raster`, `pwg-raster`,
`ipp-protocol`, `mono-clock`.

```rust
pub trait HttpExchange {
    /// POST with a streamed body; bounded response. Says whether the whole
    /// request may have reached the server when it fails.
    fn post(&mut self, uri: &str, content_type: &str, body: &mut dyn ByteSource,
            response: &mut Vec<u8>, wait: Wait) -> Result<u16, ExchangeError>;
}
pub struct ExchangeError { pub kind: ExchangeKind, pub request_may_have_arrived: bool }
pub struct IppDevice<X: HttpExchange, C: MonoClock> { .. }   // implements PrintDevice
```

### Reuse findings (code read, 2026-12)

- `ipp-protocol` frames only `Get-Printer-Attributes`, and its
  `PrinterAttributes` requires several fields. It must gain `Print-Job`,
  `Create-Job`/`Send-Document`, `Get-Job-Attributes`, `Get-Jobs`,
  `Cancel-Job`, job attributes and tolerant decoding.
- `http1-client` opens its own TCP connection, speaks HTTP/1.0, and offers only
  GET and form POST; IPP needs HTTP/1.1, `application/ipp`, a streamed or
  chunked body and an injected connector (CLAUDE.md rules 16-19). So the driver
  depends on the `HttpExchange` trait, and the adapter over `http1-client`
  waits for those extensions. **This differs from the memo**, which assumed
  `http1-client` could be used as it is.

### Operation

| `PrintDevice` | IPP |
|---|---|
| `capabilities` | `document-format-supported`, `media-col-database`, `media-ready`, `pwg-raster-document-resolution-supported`, `copies-supported`, `sides-supported` |
| `status` | `printer-state`, `printer-state-reasons` (the common model maps one to one) |
| `start` | `Get-Printer-Attributes`, `Validate-Job`; no document byte |
| `step` | `Print-Job` (or `Create-Job`, `Send-Document` per page), then poll `Get-Job-Attributes` |
| completion | `job-state` completed → `Printed`; aborted or canceled → `Failed`; processing-stopped → `Held` |
| `reconcile` | `Get-Jobs` with `job-name` = the job tag: completed → `Finished(Printed)`; pending or processing → `StillRunning`; absent → `Unknown` |
| `cancel` | `Cancel-Job` → `Requested` |

A lost response with `request_may_have_arrived` is `InDoubt`; reconcile may
resolve it. Absence from `Get-Jobs` is never proof that nothing printed.

`StatusModel { unsolicited: false, poll_idle: true, poll_busy: true,
completion: Reported, page_flow: Stream }`. A printer's "completed" is its own
claim; some report it before the paper is out.

## Paper check against the traits

| Point | Result |
|---|---|
| Documents, not only rasters | `InputForm::Document` and `PageData::Encoded` through `ByteSource` |
| One multi-page document per job | `DeviceJob::page_count` and `open_page` give `last-document`; the driver wraps `Rows` into one PWG stream |
| Reconcile needs I/O and a running state | **forced** `reconcile(tag, wait) -> Result<Reconcile, _>` and `StillRunning` |
| A name known before the send | `DeviceJob::tag` |
| Its own queue on the device | our lane still sends one job at a time; no device queue is relied on |
| No byte link | **forced** `DriverFactory::open(id, &mut dyn LinkOpener)` (PRN12) |

## Fake, properties, fuzz, coverage (when built)

A fake IPP server behind `HttpExchange`: job table, states, lost response,
purged history.

| ID | Property | Mutant it kills |
|---|---|---|
| IP-P1 | a lost `Print-Job` response never causes a second submission | retries the POST |
| IP-P2 | `reconcile` returns `Finished(Printed)` only for a completed job with the exact tag | prefix match on job name |
| PW-P1 | PWG decode(encode(r)) == r | line-repeat off by one |

Fuzz: IPP responses and PWG streams (10,000 iterations, 64 KiB, 8 MiB).
Hostile: oversize attributes, deep collections, header dimensions that do not
match the data. Security: TLS (`ipps`) and certificate handling belong to the
exchange adapter; a printer URI from discovery is untrusted (PRN12). Proofs:
none. Coverage 95%.
