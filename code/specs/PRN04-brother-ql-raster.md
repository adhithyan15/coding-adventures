# PRN04 — `brother-ql-raster`: the Brother QL raster dialect

| Field | Value |
|---|---|
| Crate | `brother-ql-raster` |
| Layer | L4, implements [PRN03](PRN03-printer-dialect.md) |
| Parent | [PRN00](PRN00-composable-print-stack.md) |
| Status | Build, wave E (milestone 1) |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

Encoder, status codec and decoder for the QL-800. It sees rows and bytes, never
text. It opens no link and builds no device: the adapter that offers it as a
`PrintDevice` is [PRN14](PRN14-brother-ql-driver.md) `brother-ql-driver`.

Sources, in this order of authority: (1) observations on a real QL-800
(2026-12-23, USB, 62 mm continuous); (2) Brother, *Software Developer's Manual,
Raster Command Reference, QL-800/810W/820NWB*, version 1.01 (section numbers
refer to it; its terms restrict redistribution, so it is not committed).

## Dependencies and capabilities

`printer-dialect`, `printer-model`, `print-media`, `print-raster`. Dev:
`test-bootstrap`. `required_capabilities.json`: `"capabilities": []`.

## API

```rust
pub enum Compression { None, PackBits }
pub struct Ql800 { pub feed_margin_dots: u16, pub compression: Compression, .. }
impl Ql800 { pub fn new(model: ModelLimits) -> Self; }  // margin: the model's least; no Default
pub struct QlGate { pub model: ModelLimits }           // Validator = QlCheck
impl StreamDialect for Ql800 { type Frame = QlStatus; type Encoder = QlEncoder; .. }

pub fn media_continuous(width_mm: u8, model: &ModelLimits) -> Option<Media>;  // table below

pub struct QlStatus {                    // the 32 bytes, decoded; `raw` keeps them all
    pub raw: [u8; 32], pub model_code: u8, pub errors: ErrorSet,
    pub media: Option<LoadedMedia>, pub kind: StatusKind, pub phase: Phase,
    pub notification: Notification, pub mode: u8,
}
pub struct LoadedMedia { pub kind: MediaKind, pub width_mm: u8, pub length_mm: u8 }
pub enum MediaKind { Continuous, DieCut, Other(u8) }
pub enum StatusKind { Reply, Completed, Error, TurnedOff, Notification, PhaseChange, Other(u8) }
pub enum Phase { Receiving, Printing, Other(u8) }
pub enum Notification { None, CoolingStarted, CoolingFinished, Other(u8) }
pub struct ErrorSet(u16);                // hand-rolled bit set, keeps every bit
pub enum StatusError { Length { expected: usize, actual: usize }, BadHeader }

pub fn parse_status(bytes: &[u8]) -> Result<QlStatus, StatusError>;
pub fn encode_status(status: &QlStatus) -> [u8; 32];            // for the simulated printer
pub fn to_printer_status(status: &QlStatus, model: &ModelLimits) -> PrinterStatus;

pub const USB_VENDOR: u16 = 0x04F9;
pub const USB_PRODUCT_PRINTER: u16 = 0x209B;
pub const USB_PRODUCT_STORAGE: u16 = 0x209E;
pub enum UsbIdentity { Printer, StorageMode }
pub fn identify(vendor: u16, product: u16) -> Option<UsbIdentity>;

pub struct QlDecoder { .. }              // incremental; used by the simulated printer (USB03)
impl QlDecoder {
    pub fn new() -> Self;
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<DecodedEvent>, DecodeError>;
    pub fn lines_buffered(&self) -> u32;
    pub fn is_idle(&self) -> bool;       // no partial command and no open page
}
pub enum DecodedEvent { Initialized, StatusRequested, Line, Page(DecodedPage) }
pub struct DecodedPage { pub raster: Raster /* Mono1 */, pub media_width_mm: u8, pub cut: bool,
    pub high_quality: bool, pub first_page: bool, pub last_page: bool }
pub enum DecodeError {
    UnknownCommand, UnsupportedCommand, BadParameter, BadLineLength,
    MissingPrintInfo, LineCountMismatch, InkOutsidePrintArea, TooManyLines, NotRasterMode,
}
```

## As built (2026-12-23)

| Above | Built |
|---|---|
| its own status parser | `parse_status` delegates the bytes to `brother-ql-lang` (one parser of untrusted replies) and names the fields; `StatusError` is `Length` or `BadHeader` |
| `QlDecoder` in `brother-ql-raster` | built in `brother-ql-lang`, with the differences in "The decoder as built" below |
| `Ql800 { feed_margin_dots, compression }` | `Ql800::new(ModelLimits)` plus private reply state (cooling, query sent); see "Model, margin and failure" |
| — | `Report::model` is `Expected` only for model code `0x38`; any other is `Other` |
| — | `QlGate`, the `ValidatorFactory` of PRN26; `idle_status(width)`, the observed reply, for fakes |
| `frame_status` buffering | the dialect keeps no bytes: `consumed == 0` asks the engine to keep them |

### The decoder as built (2026-12-26)

In `brother-ql-lang`, differing from the sketch above:

| Above | Built |
|---|---|
| `QlDecoder::new()` | `new(ModelLimits)`: every per-model number is passed in |
| — | `finish()` refuses a half command or half page, and otherwise forgets raster mode, the cut flag and the offset count; `reset()`; a failed decoder stays failed |
| `push -> Result<Vec<DecodedEvent>, DecodeError>` | `Result<Vec<DecodedEvent>, PushError>`: `PushError { events, error }` keeps what was decoded before the fault, so any chunking of a stream gives the same events and error |
| `enum DecodeError` | `DecodeError { at, kind: DecodeErrorKind }`, with `rule()` giving the PRN26 rule id |
| nine kinds | plus `OutOfOrder`, `Truncated`, `TooLarge`, `BadModel` |
| `DecodedPage { raster: Raster, media_width_mm, .. }` | the lines as the head received them, plus `line_bytes`, `tape`; `dot(x, y)` and `to_mono1()` give the un-mirrored page. No `print-raster` dependency: an adapter builds a `Raster` from `to_mono1` |

It takes what a printer takes: many jobs, status requests between pages, and
`1B 40` dropping a half page. A line past the declared count is refused before
it is stored. It does not require the invalidate run or check page numbering,
`0C`/`1A` against a page count, or cut-every against auto cut; those are the
job validator's rules.

### Model, margin and failure (2026-12-26)

* The application passes a `ModelLimits` to the dialect and to `QlGate`. Line
  counts, margins and the most pages (copies counted) of a job come from it.
  The encoder keeps its own pin table and 90-byte line so that it stays a
  separate opinion; a model that disagrees publishes no medium and takes no
  job.
* A job's feed margin is its medium's `offset_y_px`. `feed_margin_dots` only
  sets what `capabilities` publishes. A margin outside the model's range is
  `UnsupportedMedia`; no default is substituted.
* Pages times copies above `max_pages` is `BadCopies`, before any byte.
* The encoder writes a 400 byte preamble: a model whose invalidate bounds
  exclude it takes no job.
* A reply cut short never swallows the next: a header, whole or begun, inside
  the 32 bytes ends the first frame.
* The cooling warning is cleared by "turned off" and by `begin_job`.
* DI-P6: after any error but `BufferTooSmall`, or a panic out of the job source
  that the caller catches, every later call returns the same error. A page with
  rows left over, or a job whose page count changed, is `SpecChanged`, and the
  page is never ended.
* `expectations` leaves `loaded_width_mm` as `None`. `QlGate` also refuses a
  job whose raster line count differs from the expected one.

### LG-P3 is discharged here, not in `brother-ql-lang` (2026-12-26)

PRN26's LG-P3 (every encoder output for a valid job passes strict validation)
cannot be built in `brother-ql-lang`: it quantifies over an encoder's output,
and a `*-lang` crate must not depend on encoder code (PRN26, "Validate before
send"). It is built here (`src/property_tests.rs`), against `QlValidator`, with
a `cfg(test)`-only encoder defect (encoder and validator disagree on padding).
QL-P1 likewise reads the bytes back with `brother-ql-lang`'s `QlDecoder`.

## Model table (§2.3, Appendix A, and observation)

| Item | QL-800 |
|---|---|
| USB vendor id | `0x04F9` |
| product id, printer mode | `0x209B`, one configuration, one class-7 printer interface. **Verified on hardware**: interface 0, class 7 / subclass 1 / protocol 2 (bidirectional), full speed, bulk OUT `0x02` and bulk IN `0x81`, max packet 64 |
| product id, "Editor Lite" mode | `0x209E`, one interface class 8 / subclass 6 / protocol `0x50` (USB mass storage with a FAT volume), **no printer interface**. Verified on hardware |
| IEEE 1284 device ID | `MFG:Brother;CMD:PT-CBP;MDL:QL-800;CLS:PRINTER;CID:Brother LabelPrinter TypeE1;` (verified) |
| `GET_PORT_STATUS` when ready | `0x18` (verified) |
| status model code | `0x38` (series code `0x34`) |
| resolution | 300 x 300 dpi (600 dpi feed mode not used) |
| head pins | 720; one raster line is 90 bytes |
| compression, zero-line command `Z` | **not supported by this model** |
| continuous length | 150 to 11,811 lines |
| feed margin, continuous | 35 to 1500 dots; die-cut: 0 |
| invalidate | 400 zero bytes |
| job queue, job ids, history | **none** (verified): an input buffer and one job at a time |

Discovery must recognise the mass-storage identity and report it as a device in
the wrong mode, with the instruction "turn Editor Lite off on the printer",
never "no printer found" (PRN12). The stack never switches modes itself.

### Continuous media (dots)

| Width mm | Left pins | Print pins | Right pins |
|---|---|---|---|
| 12 | 585 | 106 | 29 |
| 29 | 408 | 306 | 6 |
| 38 | 295 | 413 | 12 |
| 50 | 154 | 554 | 12 |
| 54 | 130 | 590 | 0 |
| 62 | 12 | 696 | 12 |

The first version supports continuous media only; die-cut gives
`UnsupportedMedia`. Two-colour printing is out of scope.

## Commands (§3, §4)

| Name | Bytes | Notes |
|---|---|---|
| invalidate | `00` x 400 | also clears a half-sent job |
| initialize | `1B 40` | |
| status request | `1B 69 53` | never while printing |
| raster mode | `1B 69 61 01` | |
| status notification | `1B 69 21 n` | `00` = notify, the default; **not sent** |
| print information | `1B 69 7A n1..n10` | below |
| various mode | `1B 69 4D n` | `40` = auto cut |
| cut every n | `1B 69 41 n` | `01` |
| expanded mode | `1B 69 4B n` | `08` = cut at end; `01` two-colour; `40` 600 dpi |
| feed margin | `1B 69 64 lo hi` | dots |
| compression mode | `4D n` | **never sent to the QL-800** |
| raster line | `67 00 5A d0..d89` | `5A` is the length 90 |
| print, more pages follow | `0C` | |
| print, last page | `1A` | |

Print information: `n1` valid flags (`02` type, `04` width, `08` length, `40`
quality priority, `80` recovery); `n2` media type (`0A` continuous, `0B`
die-cut); `n3` width mm; `n4` length mm; `n5..n8` line count, little endian;
`n9` = 0 for the first page, 1 for others; `n10` = 0. For continuous media
`n1 = 0x86`, plus `0x40` when quality is `High`.

## Job stream

```text
preamble (once per job):  00 x400 | 1B 40
each page and copy:       1B 69 61 01 | 1B 69 7A <10>
                        | 1B 69 4D (40|00) | 1B 69 41 01 (only with cut)
                        | 1B 69 4B (08|00) | 1B 69 64 lo hi
                        | { 67 00 5A <90> } x lines
                        | 0C (not the final output page) or 1A (final)
```

The status request is `00 x400 | 1B 40 | 1B 69 53` (405 bytes), returned by
`status_request` only in `Idle` and `Preflight`, once per query round.

`QlEncoder` emits these bytes through `JobEncoder::next`: `MidCommand` inside a
page, `PageEnd` after its `0C`/`1A`. It pulls one row at a time from the
`RowSource`, so a small board needs one 90-byte line, not a page. Copies reopen
the page. "Final" means last page of the last copy.

Ticket mapping: `finishing.cut = EachPage` gives `4D 40`, `41 01`, `4B 08` (the
verified shape); `None` gives `4D 00`, no `41`, `4B 00`. `EndOfJob` is
`UnsupportedOption` until checked on hardware. Monochrome and one-sided only;
copies 1..=999.

`Compression::PackBits` returns `UnsupportedOption`; it is not implemented.

## Raster line mapping

Pins are numbered in the transmitted stream: stream bit 0 is bit 7 of `d0`. The
reference (§2.3.5) places the first byte at the *right margin* end of the head.
For page column `x` (0 = left edge as a reader sees the label):

```text
stream_bit = right_pins + (print_pins - 1 - x)
```

So the line is mirrored. On 62 mm that is `stream_bit = 707 - x`, MSB first,
1 = black, with 12 unused pins on each side. Page row 0 is sent first.
**Verified on hardware** for 62 mm continuous (printed labels read correctly).
The other widths follow the reference's table and are not hardware-verified.
Barcode scannability from this stack is **not yet verified** on hardware
(PRN10 makes it part of milestone 1).

Page fitting: `width <= print_pins` (narrower pages are padded white on the
right); rows beyond the height up to 150 are white padding; more than 11,811
rows is `TooLong`; resolution must be 300 x 300; layout must be `Mono1`; zero
width or height is `EmptyPage`. The line count in print information counts
padding rows.

## Known-good minimal job (hardware-verified)

```text
00 x400                                     invalidate
1B 40                                       initialize
1B 69 61 01                                 raster mode
1B 69 7A 86 0A 3E 00 N0 N1 N2 N3 00 00      print information; N = line count, u32 LE
1B 69 4D 40                                 auto cut
1B 69 41 01                                 cut every 1
1B 69 4B 08                                 cut at end
1B 69 64 23 00                              feed margin 35 dots
( 67 00 5A <90 bytes> ) x N                 raster lines
1A                                          print with feeding
```

No `M` and no `1B 69 21` command is sent. It corresponds to one page, one copy,
cut each page, quality `Standard`, no compression. A job of this shape (16,247
bytes, 170 lines) was accepted in 42 ms and printed.

Not yet hardware-verified: `High` quality, no-cut, more than one copy or page
(`0C`), other widths, error and cooling replies, and writing the job in several
transfers rather than one.

## Status reply (§4, 32 bytes)

| Offset | Field | Value |
|---|---|---|
| 0 | print head mark | `80` |
| 1 | size | `20` |
| 2 | reserved | `42` |
| 3 | series code | `34` |
| 4 | model code | `38` QL-800, `39` QL-810W, `41` QL-820NWB |
| 5..7 | reserved | reference: `30 30 00`; observed: `30 00 00` |
| 8 | error information 1 | bits below |
| 9 | error information 2 | bits below |
| 10 | media width mm | |
| 11 | media type | `00` none; continuous: **observed `0A`**, reference `4A`; die-cut: reference `4B` (`0B` also accepted) |
| 12..13 | reserved | `00` |
| 14 | reserved, not decoded | reference: `3F`; observed: `15` |
| 15 | mode | |
| 16 | reserved | `00` |
| 17 | media length mm | 0 for continuous |
| 18 | status type | `00` reply, `01` completed, `02` error, `04` turned off, `05` notification, `06` phase change |
| 19 | phase type | `00` receiving, `01` printing |
| 20..21 | phase number | high, low |
| 22 | notification | `00` none, `03` cooling started, `04` cooling finished |
| 23..24 | reserved | `00` |
| 25 | reserved, not decoded | reference: `00`; observed: `01` |
| 26..31 | reserved | `00` |

Observed idle reply with 62 mm continuous tape and no errors:

```text
80 20 42 34 38 30 00 00 00 00 3e 0a 00 00 15 00
00 00 00 00 00 00 00 00 00 01 00 00 00 00 00 00
```

**Correction from phase 0.** The earlier spec took media type `4A` from the
reference and rejected anything else, which would have refused this printer.
The parser checks only the length and offsets 0, 1 and 2. An unknown media type
parses as `MediaKind::Other`, giving no loaded media and therefore "not ready".
Offsets 14 and 25 are preserved in `vendor.raw`, never interpreted.

`ErrorSet` bits 0..7 are information 1; bits 8..15 are information 2:

| Bit | Information 1 (offset 8) | maps to | Information 2 (offset 9) | maps to |
|---|---|---|---|---|
| 0 | no media | `MediaEmpty` | replace media | `MediaMismatch` |
| 1 | end of media (die-cut) | `MediaEmpty` | expansion buffer full | `BufferFull` |
| 2 | cutter jam | `CutterFault` | communication error | `CommunicationError` |
| 3 | not used | `Other` | comm buffer full (not used) | `BufferFull` |
| 4 | printer in use | `Busy` | cover open | `CoverOpen` |
| 5 | printer turned off | `PoweredOff` | cancel key (not used) | `Other` |
| 6 | high-voltage adapter (not used) | `HardwareFault` | media cannot be fed | `MediaJam` |
| 7 | fan motor (not used) | `HardwareFault` | system error | `HardwareFault` |

Every set bit maps to severity `Error`, including "not used" ones. Notification
`03` adds a `Cooling` warning; `04` removes it. State: any error gives
`Stopped`; else phase printing gives `Processing`; else `Idle`.

## `StreamDialect` behaviour

`StatusModel { unsolicited: true, poll_idle: true, poll_busy: false,
completion: Reported, page_flow: AwaitEachPage }`. `connect_bytes` is empty.
`frame_status` frames on 32 bytes; a frame not starting `80 20 42` is
`Unrecognised` and consumes one byte.

| Status received | Verdict while a job runs |
|---|---|
| any with an error bit, or type `02` | `Error` |
| type `04` turned off | `Lost` |
| type `01` completed | `PageDone` |
| type `06`, phase receiving | `ReadyForNext` |
| type `06`, phase printing | `Busy` |
| type `05`, cooling started | `Extend` |
| type `00`, type `05` other, unknown | `Continue` |

Observed timing for one page: phase change (printing) at +42 ms from the first
byte written, completed and phase change (receiving) at +1398 ms. A read with
nothing pending returns 0 bytes at once, so the engine paces its own polls.

Because the printer reports completion, a QL job over USB can be confirmed by
the device itself (PRN09). That report means the printer finished, not that the
label is legible or scannable.

## Printer behaviour the simulation must copy (§1, §5)

- Over USB, printing may start as raster data arrives, before the print command.
- No command may be sent between a page and its completion.
- Normal replies per page: phase change (printing), completed, phase change
  (receiving). "Completed" can arrive before the paper stops moving.
- On error: one `error` status; all received data is discarded.
- When cooling: notification `03`, empty IN packets and refused OUT data, then
  `04` and printing resumes.
- Bulk IN reads must request a multiple of the max packet size: a shorter
  buffer overran on hardware, lost the reply and stalled the pipe (USB00/USB03
  own this rule).

## Fake

`QlDecoder` plus `encode_status` are the printer half of USB03's simulated
printer, which injects cover open, no media, cutter jam, cooling, dropped or
duplicated completion, garbage status and power-off.

## Properties

| ID | Property | Mutant it kills |
|---|---|---|
| QL-P1 | `QlDecoder` makes of the job each page padded to print width and at least the model's least rows, for every copy | unmirrored column mapping |
| QL-P2 | any output buffer sizes give the same bytes (DI-P1) | loses a row where a buffer fills |
| QL-P3 | every raster line is 90 bytes and margin pins are 0 | inks a margin pin |
| QL-P4 | the declared line count equals the lines sent | declares the unpadded height |
| QL-P5 | `parse_status(encode_status(s)) == s` | swapped error bytes |
| QL-P6 | every 16-bit error value survives, and any set bit is not ready | masks unused bits |
| QL-P7 | exactly the final output page ends the job | every copy's last page does |
| LG-P3 | every accepted job passes strict validation | pads one line short |
| QL-P8 | a failed encoder stays failed and never ends the faulty page | forgets the failure |
| QL-P9 | a page with rows left over is never ended | cuts it short |
| QL-P10 | the feed margin is the medium's | uses the dialect's own |
| QL-P11 | pages times copies above the model's cap are refused | accepts them |
| QL-P12 | the gate refuses another line count | does not count |
| QL-P13 | the dialect claims no loaded width | reads it off the medium |
| QL-P14 | on every tape, quality, cut and margin the job is exactly the specified bytes | never flags high quality |
| DI-P2 | chunking does not change frames | drops a partial reply |
| DI-P5 | one query a round, none while printing | asks in any phase |

The defects are `cfg(test)` switches in the encoder and dialect
(`src/flaws.rs`), held there by `tests/no_test_hooks.rs`. The crate also passes
`printer-dialect`'s conformance kit with no exemption, and
`tests/faults.rs` injects printer and job-source faults, each asserted handled
and recovered from.

## Golden tests (hardware-verified bytes)

`tests/golden.rs`: for a `696 x N` page (N = 150 and one N >= 256, so the
little-endian count is exercised), default ticket and `Ql800` defaults, the
concatenated job bytes before the first raster line and after the last equal the
known-good header and footer above, **byte for byte, written as literals in the
test**. Total length is `header + 93 * N + 1`, each line starts `67 00 5A`, and
a single dot at column 0, then 695, sets exactly stream bit 707, then 12.
`tests/golden.rs` also: the observed idle reply parses as ready, 62 mm
continuous. Changing any of these bytes needs a new hardware check.

## Fuzz, hostile, proofs, coverage

- E4: `parse_status` (exact and wrong lengths); `QlDecoder::push` on mutated
  valid jobs with random chunking; encoding on byte-decoded pages and tickets.
  Budgets: 10,000 iterations (the encoder: in release; 1,000 in debug, which
  reads every dot back), 4 KiB input (decoder: 64 KiB), 2 MiB heap,
  1,000,000 steps.
- Hostile: truncated at every offset; all 65,536 error pairs; all 256 values of
  each status byte; `67 00 FF`; line count `0xFFFFFFFF`; lines before print
  information; 11,812 lines; page 697 wide; copies 0 and 1000.
- SAT/Warrant candidates: error bytes to reason set; status to verdict;
  `stream_bit(x)` to `(byte, mask)`; `n1` flag assembly. Fallback: exhaustive
  (all domains are small), labelled as such.
- Coverage 95%.
