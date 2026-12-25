# PRN00 — Composable print stack

| Field | Value |
|---|---|
| Status | Draft (specification, architecture v2; no implementation yet) |
| Implements | [PRN00 plan](PRN00-print-stack-plan.md), with the divergences listed below |
| Builds on | TXT00, P2D00, DT04, VOS10, Spec 13, CI-S16, VER00, VER01, VER05, VER06 |
| Tooling gaps | https://github.com/adhithyan15/coding-adventures/issues/22650 |

## Overview

A foundation of small Rust crates for **any printer, any media and any
transport**, and for driving cheap, unreliable devices reliably. The first
content priority is **labels with barcodes**, ahead of general pages, office
printers and halftoning. The crates are
general: status, events, durable storage, idempotency, queues, scheduling,
placement and USB are usable by programs that never print.

The first device is a 300 dpi label printer (Brother QL-800) on 62 mm
continuous tape, over USB, from macOS. It is the first *instance* of each
interface, not their shape. USB is the only transport built now; the link and
driver interfaces must also fit BLE, TCP (raw port 9100, LPD), IPP and serial.

Every layer has one narrow interface, at least one real implementation and a way
to inject that layer's failures. No shared crate calls the operating system.

## Older operating systems

A deployment may include old operating systems. Support for them is optional:
[PRN24](PRN24-print-server-protocols.md) (the box as a network printer)
serves software that prints through an operating-system driver, and
[USB04](USB04-usb-host-windows.md) holds the native Windows position. Support on
old systems is **unverified** until run on them.

## Other computers, and being offline

A machine running this stack may need to talk to other computers, not only to
printers: over USB, serial, Wi-Fi, Ethernet, LTE and whatever is added later
([DIO07](DIO07-edge-uplinks.md)). A new bearer changes no application protocol,
local printing never depends on an uplink, and nobody infers a print outcome
from silence. Data at rest may need to be encrypted
([DIO10](DIO10-edge-encryption-at-rest.md)). Specified only.

## Three rules that hold everywhere

1. **Content line.** Only text crates know text. Below the planner everything
   sees pages, rasters or bytes.
2. **Authority line.** Reusable crates receive the clock, storage, links,
   randomness and USB as parameters. Only a program's `main` picks
   implementations (CLAUDE.md rules 16 to 19).
3. **Effect line.** From the first job byte handed to a link, a failure that is
   not a device-reported error is *in doubt*, and nothing retries it
   automatically, at any layer.

## Layer diagram

```text
 L10 pool        print-pool: capability filter, load-aware choice, failover rules
 L9  queue       print-queue -> durable-queue -> idempotency-store -> record-log -> LogMedium
                                  ^ ordering policy / scheduler: "which item next"
                                  sealed-records sits at the store seam above record-log (DIO10)
 ------------------------------------------------------------------------------------------
 L8  content     text | barcode | image | scene | encoded document    (print-cli sources)
 L7  layout      layout-ir, layout-block, TXT00 trio, bitmap-font, layout-text-measure-trio,
                 label-barcode (symbology crates -> integer-dot rectangles)
 L6  document    print-document: Document = pages; Page = Scene | Raster | Encoded
 ============ content line: nothing below knows what text is =============================
 L5  planning    print-plan: negotiate the input form with the driver, convert
                 paint-vm-raster (scene -> raster), halftone, print-raster conversions
 L4  driver      PrintDevice trait (printer-model)
                   stream family:   print-session<StreamDialect, ByteLink>  (QL, ESC/POS, ZPL, ...)
                   exchange family: IPP driver over an HTTP exchange        (specified only)
 L3  link        device-link: ByteLink | PacketLink | Connector
 L2  physical    usb-printer-class | usb-cdc-acm | tcp | ble-gatt | rfcomm | uart    (adapters)
     radio       bt-core traits <- bt-bluez | bt-corebluetooth | app core | bt-fake   (BT00)
 L1  bus         UsbHost / UsbDevice  <- usb-host-macos | -linux | -windows | usb-host-stack
 L0  controller  UsbHostController    <- usb-hcd-fake | max3421e | dwc2 | rp2040  (under usb-host-stack)

 Upward flow:  bytes -> dialect status frames -> PrinterStatus -> events -> event-hub
               -> subscribers (print-queue, print-pool, CLI, UI)
 Base:         device-identity (who a device is; used by L2, L4 and discovery)
 Sideways:     mono-clock (deadlines), fault-plan (every fake), DriverRegistry (discovery)
 Languages:    command-stream <- *-lang parsers (PRN26): validate jobs before L4 sends them,
               decode them in fakes and in capture analysis

 Network side (DIO07): other computers <-> the box, above L9
   protocols   HTTP API | raw 9100, LPD, IPP | stream requests | sync, heartbeats
   route       which bearer may carry which traffic, within its data budget
   endpoints   ByteLink | PacketLink | Connector | Acceptor
   bearers     Ethernet | Wi-Fi | LTE | USB gadget | serial | Bluetooth
   health      printer polls (through L4) and self-checks -> event-hub -> heartbeat
```

## Sub-specifications

Build status: **build** means implemented in this effort; **specify** means the
specification is written and no code is.

| Spec | Crates or subject | Status |
|---|---|---|
| [DIO00](DIO00-fault-plan-and-device-link.md) | `fault-plan` (Part A), `device-link` (Part B) | build |
| [DIO01](DIO01-mono-clock.md) | `mono-clock` | build |
| [DIO02](DIO02-packet-link-adapters.md) to [DIO05](DIO05-serial-link.md) | packet adapters, TCP, BLE, serial links | specify |
| [DIO06](DIO06-device-identity.md) | `device-identity`: device identity and the IEEE 1284 device-ID parser | build |
| [DIO07](DIO07-edge-uplinks.md) | edge uplinks: bearers, route policy, data budgets, computer-to-computer protocols | specify; model, fakes and OS Ethernet/Wi-Fi to be built at milestone 5 |
| [DIO10](DIO10-edge-encryption-at-rest.md) | encryption at rest on the box: `sealed-records`, `key-provider`, key placement, unlock and revocation | specify |
| [BT00](BT00-bluetooth-overview.md) to [BT03](BT03-bluetooth-debugging.md) | generic Bluetooth: traits, LE and Classic links, printer profiles, backends, D-Bus client, traces and decoders | specify |
| [EVT00](EVT00-event-hub.md) | `event-hub` | build |
| [DQ00](DQ00-record-log.md) | `record-log` | build |
| [DQ01](DQ01-record-log-fs.md) | `record-log-fs` | build |
| [DQ02](DQ02-durable-queue.md) | `durable-queue`, including priority and reprioritise | build |
| [DQ03](DQ03-schedule-policy.md) | `schedule-policy`: generic ordering policy and scheduler | build |
| [DQ04](DQ04-durable-lifecycle.md) | `durable-lifecycle`: generic lifecycle tracker, stages confirmed by external events such as scans | build |
| [IDM00](IDM00-idempotency-store.md) | `idempotency-store` | build |
| [PLC00](PLC00-consistent-hash-ring.md) to [PLC03](PLC03-load-aware-choice.md) | `consistent-hash-ring`, `rendezvous-hash`, `jump-hash`, `load-aware-choice` | build |
| [PRN01](PRN01-print-raster-and-paint-vm-raster.md) | `print-raster`, `paint-vm-raster` | build |
| [PRN02](PRN02-printer-model.md) | `printer-model` | build |
| [PRN03](PRN03-printer-dialect.md) | `printer-dialect` (`StreamDialect`) | build |
| [PRN04](PRN04-brother-ql-raster.md) | `brother-ql-raster` | build |
| [PRN05](PRN05-print-session.md) | `print-session` | build |
| [PRN06](PRN06-print-media.md) | `print-media` | build |
| [PRN07](PRN07-print-document.md) | `print-document` | build |
| [PRN08](PRN08-print-plan.md) | `print-plan` | build |
| [PRN09](PRN09-print-queue.md) | `print-queue` | build |
| [PRN10](PRN10-print-cli.md) | program `print-cli` | build |
| [PRN11](PRN11-print-pool.md) | `print-pool` | build |
| [PRN12](PRN12-print-discovery.md) | discovery and `DriverRegistry` | build (USB source only) |
| [PRN13](PRN13-label-barcode.md) | `label-barcode` | build |
| [PRN14](PRN14-brother-ql-driver.md) | `brother-ql-driver`: the QL `DriverFactory` | build |
| [PRN24](PRN24-print-server-protocols.md) | edge box as a network printer: raw 9100, LPD, IPP server | specify |
| [PRN20](PRN20-esc-pos-dialect.md) to [PRN23](PRN23-pcl-and-postscript-notes.md) | ESC/POS, ZPL, PWG raster with IPP driver, PCL and PostScript notes | specify |
| [PRN26](PRN26-printer-language-parsers.md) | `command-stream`, `*-lang`: printer language parsers and validate-before-send | specify; proposed build: `command-stream`, `brother-ql-lang`, then `esc-pos-lang` |
| [PRN27](PRN27-fake-printers-and-chaos.md) | fake printers, fault catalogue, per-layer and black-box chaos testing, device quirks table | specify |
| [OBJ00](OBJ00-object-store-interface.md) | `object-store`: blob interface, local implementation first, faulty fake | specify |
| [IMG10](IMG10-halftone.md) | `halftone` | build, later |
| [FNT06](FNT06-bitmap-font.md) | `bitmap-font`, `text-bitmap-font` | build |
| [FNT07](FNT07-layout-text-measure-trio.md) | `layout-text-measure-trio` | build |
| [USB00](USB00-usb-host-core.md) | `usb-host-core` (seam A) | build |
| [USB01](USB01-usb-host-macos.md) | `usb-host-macos` | build |
| [USB02](USB02-usb-host-linux.md) | `usb-host-linux` | build, hardware check later |
| [USB03](USB03-usb-host-fake-and-printer-class.md) | `usb-host-fake`, `usb-printer-class` | build |
| [USB04](USB04-usb-host-windows.md) | Windows backend | specify |
| [USB05](USB05-usb-host-stack.md) | `usb-host-stack` and the host-controller trait (seam B) | build |
| [USB06](USB06-usb-hcd-fake.md) | `usb-hcd-fake` | build |
| [USB07](USB07-usb-hcd-bare-metal.md) | bare-metal host controllers (MAX3421E, DWC2, RP2040, PIO-USB) | specify |

Crates live in `code/packages/rust/<name>`; the program in
`code/programs/rust/print-cli`.

## Boundaries and their fakes

| Boundary | Interface | Real | Fake / failure injection |
|---|---|---|---|
| content | `PageSource` (PRN07) | text and barcode label sources in `print-cli`; image and encoded later | fixed pages, failing source |
| barcode | `SymbolEncoder` (PRN13) | the repository's symbology crates | scripted encoder returning bad geometry |
| measuring | `layout_ir::TextMeasurer` | `TrioMeasurer` | stub trio in tests |
| text | TXT00 `FontResolver`, `FontMetrics`, `TextShaper` | `text-bitmap-font` | unknown font, unsupported codepoints |
| raster stream | `RowSource` (PRN01) | `Raster`, renderer bands, halftone | scripted producer that fails mid-page |
| rendering | `paint_vm_runtime::PaintRenderer` | `paint-vm-raster` | hostile scenes |
| driver | `PrintDevice` (PRN02) | `print-session`, built for the QL by `brother-ql-driver` (PRN14) | scripted device (PRN02) |
| dialect | `StreamDialect` (PRN03) | `brother-ql-raster` | its decoder drives the simulated printer |
| job validation | `JobValidator`, `ValidatorFactory` (PRN26) | `brother-ql-lang` | `FaultingValidator`: rejects, fails mid-send, accepts everything |
| link | `ByteLink`, `PacketLink`, `Connector` | `usb-printer-class` pipe | memory links + `FaultPlan` |
| USB device | `UsbHost`, `UsbDevice` | macOS, Linux, `usb-host-stack` | `usb-host-fake` |
| USB controller | `UsbHostController` | specified only | `usb-hcd-fake` |
| time | `MonoClock`, `Pacer` | program's monotonic clock | `SimClock` |
| data at rest | `RecordSource`/`RecordStore`, `KeyProvider` (DIO10) | specified only | `FaultyKeyProvider`, faulty random: the DIO10 fault matrix |
| log storage | `LogMedium` | `record-log-fs` | in-memory and faulty media |
| events | `event_hub::Hub` | in process | slow or lagging subscriber |
| network side | `Bearer`, `Acceptor`, `BearerDialer` (DIO07) | specified only | `uplink-fake`: the DIO07 fault matrix |
| label document storage | `ObjectStore` (OBJ00) | specified only | `FaultyStore`: the OBJ00 catalogue |

## Content independence (invariant)

1. Only the text layers (`bitmap-font`, `text-bitmap-font`,
   `layout-text-measure-trio`, `label-barcode`, the layout step inside the text
   source) may know or care what text or data is printed.
2. `printer-model`, `printer-dialect`, `brother-ql-raster`, `brother-ql-driver`, `print-session`,
   `command-stream`, the `*-lang` crates,
   `device-link`, `device-identity`, every USB crate, `durable-queue`, `idempotency-store`,
   `record-log` and the placement crates accept only rasters, bytes and typed
   settings. None of them depends on a font, text, layout or paint crate,
   **including as a dev-dependency**. A `JobTicket` holds settings and no
   content.
3. `paint-vm-raster` renders any `PaintScene`; it has no notion of text beyond
   the `PaintGlyphRun` instruction.
4. Changing the text, or the kind of content, changes only the pages handed to
   the planner. Driver behaviour depends on the rows or bytes it receives and on
   the ticket.
5. Adding a content kind touches no driver, link or USB code. Adding a printer
   language touches no content, raster or USB code.

Check: the dependency rule in item 2 is asserted by a test in `print-cli` that
reads those crates' `Cargo.toml` files (passed in with `include_str!`).

## Content, raster and planning

A page is device independent: a vector scene, a raster, or an already-encoded
document (PRN07). A driver declares which input forms it accepts
(`PrinterCapabilities`, PRN02). `print-plan` (PRN08) takes the first form in the
driver's order that the content can reach and lists the conversion steps. No
reachable form is a typed error, never a silent downgrade. Media (PRN06) carry
size, form (sheet, roll, die-cut, fan-fold), shape (including round),
margins and colorants. Rasters (PRN01) have several pixel layouts and a
row-at-a-time form, so a device with a few kilobytes of memory can print a page
it cannot hold.

### Barcodes

A barcode is not an image that may be scaled. `label-barcode` (PRN13) takes
module runs or module grids from the repository's symbology crates, gives every
module a whole number of device dots, keeps the mandatory quiet zones, checks
the module size against the device's resolution, prints a human-readable line
under linear codes, and returns a typed error when the code cannot be printed
scannably on the medium. `paint-vm-raster` renders its rectangles pixel exact.

## Links and USB

A **link** is one connection epoch and never reconnects itself or retries a
write. `ByteLink` carries ordered bytes; `PacketLink` keeps packet boundaries,
so BLE and interrupt endpoints are not disguised as streams (DIO00). IPP is not a
link: it is a request/response protocol implemented as a `PrintDevice`.

USB works **with or without an OS**. Every byte of USB knowledge (descriptors,
enumeration, control sequencing, class requests, error recovery) is in our
`no_std` code; what lies beneath is only a way to move transfers.

```text
 class drivers   usb-printer-class, storage-mode detection
 seam A          UsbHost / UsbDevice          (USB00): an addressed, configured device
                   OS backends (USB01, USB02, USB04) | usb-host-fake | usb-host-stack (USB05)
 seam B          UsbHostController            (USB05): ports and pipes
                   usb-hcd-fake (USB06) | bare-metal controllers (USB07)
```

## Validate before send

The bytes of a job are parsed back and checked, by code independent of the
encoder, against the language's rules, the model's limits and the loaded media
([PRN26](PRN26-printer-language-parsers.md)). A job that fails a dry run is
rejected and none of it is sent. A second check gates each chunk while sending.
Binary languages are defined by command tables, text languages by grammar files.

## Outcomes and the effect line

```rust
pub enum JobOutcome {
    Printed,               // the device reported completion of every page and copy
    Sent,                  // the device accepted all bytes; it has no completion signal
    Failed(Failure),       // says whether an effect started, and how many pages completed
    InDoubt(Doubt),        // the job may or may not have printed
}
```

Rules every layer keeps (types in PRN02):

1. `InDoubt` is never retried by any layer. Only an explicit resolution, by a
   human or by a definite answer from the device, moves it on.
2. From the first write of job bytes, any failure that is not an error reported
   by the device is `InDoubt`. Some printers print while still receiving.
3. A layer may retry only operations with no physical effect (enumerate, open,
   descriptor read, status query).
4. `Sent` is never presented as `Printed`, and is done only by the opt-in
   below.

**Every job needs confirmation.** `Printed` comes only from a device-reported
completion. A `Sent` job waits until a person or an external event (for example a
scan of the printed code, which can carry the job's identifier, PRN02) confirms
it or denies it. The one exception is chosen per job ticket at submission:
`confirmation: Required | AutoAcceptSent` (default `Required`). With
`AutoAcceptSent` a `Sent` outcome is settled with `Confirmation::Assumed`, which
queries and events keep distinct from device, person and observation
confirmations (PRN09). It never applies to `InDoubt`.

## Reliability: durable primitives first

The device used first has no job queue, no job identifiers and no completion
history. Reliability is therefore ours, built bottom up from parts that know
nothing about printing:

```text
record-log (DQ00, DQ01)    append, checksum, sync; one record is the atomic unit
idempotency-store (IDM00)  meaning of a repeated request: fresh, in progress, replay, conflict
durable-queue (DQ02)       claim -> begin_effect (synced) -> settle; crash after begin_effect = InDoubt
ordering policy (DQ03)     which ready item is claimed next
print-queue (PRN09)        one worker per device lane, preflight, outcome to queue transition
lifecycle tracker (DQ04)   stages after printing, each confirmed by an external event
print-pool (PRN11)         several printers
```

- A repeated submit with the same idempotency key returns the first item and
  does not print twice. Retention of completed keys is bounded (IDM00): after
  expiry a repeated key is a new request.
- A crash before `begin_effect` returns the item to ready. A crash after it
  makes the item in doubt.

### Priority and scheduling

First-in, first-out is not enough. Each queued item carries an
application-supplied priority and an optional deadline that can raise its urgency
as time runs out, and its priority can be changed after submission with **one**
durable record. A generic ordering policy (DQ03) decides which eligible item is
next, for example "items whose deadline is near first", or "higher-value items
first within a limited time budget". The application supplies the rules.
Consumers, including `print-queue`, ask for the next item and never learn why it
came first. Semantics, and the decision on reusing the repository's existing
scheduler and heap work, are in DQ02 and DQ03.

### After printing

A printed label is often only the first stage of the thing it labels: a later
stage may be confirmed by someone applying it, or by a scan. DQ04 is a generic,
durable tracker of named stages, each advanced by an external event, idempotently
and in the allowed order. It knows nothing about printing; the application names
the stages.

### Several printers

Hashing alone does not give even load: devices differ in media, capability,
speed and health. `print-pool` filters devices that can satisfy a job and can
print now, binds jobs late (an idle healthy device takes the next eligible one),
and uses the generic placement crates
[PLC01](PLC01-rendezvous-hash.md) and
[PLC03](PLC03-load-aware-choice.md) for affinity and
load-bounded choice. A started or in-doubt job is pinned to its device and is
never moved automatically (PRN11).

## Status and events

Status follows the IPP `printer-state` and `printer-state-reasons` vocabulary,
with the vendor's raw frame preserved (PRN02). Connection, device and job events
travel through `event-hub` (EVT00): a bounded, pull-based hub where the publisher
never blocks and never calls subscriber code. An overflowing subscriber receives
one `Lagged { missed }` and resynchronises from retained latest state, which is
also replayed to new subscribers.

## `no_std`

| `no_std` (some with `alloc`) | `std` |
|---|---|
| `command-stream`, `brother-ql-lang`, `esc-pos-lang`, `mono-clock`, `fault-plan`, `device-identity`, `device-link`, `event-hub`, `record-log`, `idempotency-store`, `durable-queue`, `schedule-policy`, `durable-lifecycle`, `print-queue`, `print-pool`, `print-discovery`, placement crates, `print-media`, `print-raster`, `halftone`, `bitmap-font`, `printer-model`, `printer-dialect`, `brother-ql-raster`, `print-session`, `brother-ql-driver`, `usb-host-core`, `usb-printer-class`, `usb-host-stack` | `zpl-lang`, `tspl-lang`, `epl2-lang` (grammar toolchain, PRN26), `record-log-fs`, `print-document`, `print-plan`, `label-barcode`, `paint-vm-raster`, `text-bitmap-font`, `layout-text-measure-trio`, `usb-host-fake`, `usb-hcd-fake`, `usb-host-macos`, `usb-host-linux`, `print-cli` |

Each crate's specification is authoritative for its own row. One reused crate
must change first: `rng` becomes `#![no_std]` (it has no `std::` use today). A
bare-metal target build is not part of this effort.

## Time

Deadlines use `mono-clock` (DIO01): integer microsecond `Ticks`, a `MonoClock`,
a `Pacer` and `Wait { NoWait, Until(Ticks) }`. `wall-clock` is used only for
human timestamps and retention ages, injected separately, because wall time can
jump. USB backends take relative `core::time::Duration` timeouts.

## Failure model

| Class | Examples | Where handled |
|---|---|---|
| hostile data | NaN, huge sizes, truncated buffers, forged log records | every parser and renderer returns a typed error |
| resource limit | oversized raster, deep tree, long ID string | fixed limits, checked arithmetic |
| link | timeout, partial write, disconnect, stall, busy, slow | `device-link`, USB layers |
| device | cover open, no media, wrong media, overheating | `print-session` via status |
| device mode | printer presenting as a USB disk | discovery reports the wrong mode, never "no printer" |
| ambiguity | lost completion, unknown progress | `InDoubt` |
| crash | power loss, process kill, torn or lost writes | `record-log` recovery, `durable-queue` |
| duplicate request | client retry | `idempotency-store` |
| overload | slow event subscriber, full queue or log | bounded buffers, typed errors |
| host | access denied, interface claimed elsewhere | typed `UsbError` |

No library code may panic on any input: no `unwrap`, `expect` or indexing
reachable from external data. Every fake takes faults from a `FaultPlan`
(DIO00); nothing is patched at runtime (CI-S16).

## Cross-layer simulation

**Device stack** (`print-session`, no text crates): the session over
`brother-ql-raster`, `usb-printer-class` and `usb-host-fake`, for at least 2,000
seeded cases. Each: random rasters up to the media width, 1 to 3 copies, a
generated `FaultPlan`, one or two jobs.

| ID | Invariant |
|---|---|
| SIM-1 | no panic |
| SIM-2 | every started job finishes, within a bounded number of steps, with exactly one outcome |
| SIM-3 | one job produces at most `copies` complete prints |
| SIM-4 | after `Failed`, the complete prints of that job equal the reported pages completed and are fewer than requested |
| SIM-5 | after `InDoubt` without resolution, no further job bytes are sent |
| SIM-6 | on `Printed`, each decoded page equals the input raster placed on the media |
| SIM-7 | with an empty fault plan the outcome is `Printed` |

Mutant check: a loop that retries after a lost completion must violate SIM-3.

**Queue stack** (`durable-queue`, DQ02): a model-based test injects every crash
kind at every storage call and checks that no acknowledged submit is lost, a key
yields at most one item, and an item whose effect began is never claimed again
without an explicit resolution.

**Content to device** (`print-cli`): text through the text source and planner to
the simulated printer; the decoded page equals the planned raster. "Hello World"
is the first golden input, plus generated strings including unsupported
codepoints. A label with text and a barcode is the milestone golden input, and
its code is read back from the raster (PRN13).

Failure output is opaque (case number and failure ID only), per VER00 §7.3.

### Fake printers and chaos

[PRN27](PRN27-fake-printers-and-chaos.md) specifies behavioural fake printers
behind the same interfaces as the real devices, a fault catalogue, a harness per
layer (against the fake of its direct dependency and against a fake printer at
the bottom of the real stack), a black-box harness for the deployed service, and
a table of facts seen on real hardware that the fakes must reproduce.

## Verification bar (every new crate, and every reused crate hardened)

| Rung | Requirement |
|---|---|
| E0 capabilities | `required_capabilities.json`, generated `src/capabilities.rs`, `effect_certificate.json`; BUILD runs `ca-capability-analyzer --check-module` and `--verify-cert` |
| E1 unit + coverage | BUILD on Linux: `cargo tarpaulin --locked -p <c> --lib --tests --engine llvm --skip-clean --include-files '<c>/src/*' --fail-under 95 --out Stdout`; no silent skip for new crates |
| branch coverage | `RUSTC_BOOTSTRAP=1`, `RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch"`, `llvm-cov report --show-branch-summary` (method in `hnl-builder/README.md`); target 95%, figure in README, labelled **ungated** |
| E3 properties | numbered properties, each a `check_property` test with `num_tests > 0`, fixed seed, and one mutant that must fail |
| E4 fuzz | `fuzz_target` over every untrusted input; labelled **semantic / black-box-uninstrumented** |
| hostile input | `tests/hostile.rs` |
| E5 proofs | Warrant + `warrant-ir`; else DRAT-checked miter (`cdcl-sat` + `drat-check`, pattern `fixed-point/tests/sat_q16_add_sub.rs`) labelled **proved-over-model**; else **not-yet-provable** with the reason |
| Miri | the FFI crates only (USB01, USB02) |
| report (VER01) | `ca-assurance-report` with `--allow-unverified`; a rung that is not live is `not-live`, never `pass`; exemptions are computed with `approved: false` |

### Property and fuzz API (as it exists today)

Crate `coding_adventures_test_bootstrap` (dev-dependency, `../test-bootstrap`):

```rust
pbt::PbtOptions { num_tests, max_retries, max_shrink_steps, is_ci }
pbt::check_property(seed: u64, &PbtOptions,
    gen: Fn(&mut prng::SplitMix64) -> Result<T, String>,
    prop: Fn(&T) -> bool + RefUnwindSafe,
    shrink: Fn(T, &dyn Fn(&T) -> bool) -> (T, usize)) -> Verdict
fuzz::FuzzOptions { max_iterations, seed, max_input_len, base_energy }
fuzz::fuzz_target(&[Vec<u8>], &FuzzOptions,
    FnMut(&[u8], &mut CoverageBitmap) -> FuzzOutcome) -> FuzzReport   // .is_clean()
fuzz::FuzzOutcome { Pass, Crash { kind, frames }, Timeout, Oom }
counting_alloc::{CountingAllocator, measure}
```

- Set `is_ci: true` always: the failure message then carries only a digest
  (with `false` it prints the values).
- There is no stateful property API. Stateful layers write their own operation
  sequence generator and reference model and feed it to `check_property`.
- `fuzz_target` does not catch panics or enforce budgets. The target wraps its
  call in `catch_unwind` (`Crash`), counts steps (`Timeout`), and reads
  `counting_alloc::measure` with `CountingAllocator` installed as
  `#[global_allocator]` in the test binary (`Oom`). Statistics of `None` fail
  the test.
- A mutant is a second function or type passed into the same property body. No
  source rewriting and no patching.

**Default budgets** unless a specification says otherwise: 10,000 iterations,
4 KiB input, 1 MiB heap per case, 1,000,000 logical steps per case.

### Crate skeleton

`Cargo.toml` (name = directory, edition 2021, path dependencies), `BUILD`
(`cargo test --locked`, `--release` tests, clippy `-D warnings`, `cargo doc`
with `RUSTDOCFLAGS="-D warnings"`, capability checks, coverage in
`BUILD_linux`), `README.md`, `CHANGELOG.d/_meta.md` plus one shard, entry in
`code/packages/rust/Cargo.toml` `members`. Literate comments. Third-party
dependencies only from
`code/specs/data/third-party-dependencies/rust-allowlist.json`; this stack uses
`libc` (Linux backend) and nothing else; the text-language parsers of PRN26, when
built, add `regex` through the grammar crates.

```json
{ "$schema": "https://raw.githubusercontent.com/adhithyan15/coding-adventures/main/code/specs/schemas/required_capabilities.schema.json",
  "version": 1, "package": "rust/<name>", "capabilities": [],
  "justification": "Pure computation. No filesystem, network, process, or environment access." }
```

## Gap labels (the pull request lists all of them)

- branch coverage is measured but ungated
- macOS FFI line coverage is unmeasured
- fuzzing is semantic / black-box, without instrumented coverage
- proofs are partial (`proved-over-model` / `not-yet-provable`)
- E2 simulated host is `not-live` (these fakes are tests, not the VER host)
- publishing verdict is `report-only`
- hardware verification covers one job shape on 62 mm continuous tape (PRN04);
  other widths and options, most status replies, the Linux backend and every
  bare-metal host controller are unverified
- barcode scan reliability is unverified until printed samples have been read by
  a scanner; the module-size defaults claim no standard's conformance
- the second printer languages exist only on paper, so the driver traits are
  proven against one implementation
- flash behaviour is modelled in `LogMedium` but unproven on real flash

## Hardening of reused crates

`pixel-container`, `paint-instructions`, `paint-vm-runtime`, `layout-ir`,
`layout-block`, `layout-to-paint`, `text-interfaces`, `png`, `paint-codec-png`,
`wall-clock`, `rng` are brought to the same bar; any crate that DQ00 to DQ03 or
PLC00 to PLC03 reuse joins the list, as do `barcode-layout-1d`, `barcode-2d`
and the ten symbology crates (PRN13, which also requires them to stop depending
on native text and renderers). Every panic found is fixed with a
regression test. Known starting points:

| Crate | Finding |
|---|---|
| `pixel-container` | `new`/`from_data` panic on overflow or wrong length; public fields let `data` disagree with `width*height*4`, so `pixel_at` can panic |
| `layout-to-paint` | an unresolvable font silently drops the text |
| `png` | `write_png_rgba` opens files from a library (rule 17) |
| `wall-clock` | `SystemClock` is not monotonic |

## Build order and milestones

Priority: a barcode label first; then durability, idempotency, priority
scheduling and lifecycle tracking; then pool, images, halftoning and office
pages.

One crate per commit. Crates in one wave can be built in parallel.

| Wave | Crates |
|---|---|
| A | `mono-clock`, `device-identity`, `fault-plan`, `print-media`, `bitmap-font`, `usb-host-core`, `event-hub`, `record-log`, the placement crates |
| B | `print-raster`, `device-link`, `text-bitmap-font`, `layout-text-measure-trio`, `idempotency-store`, `record-log-fs` |
| C | `printer-model`, `paint-vm-raster` (`Mono1`), `usb-host-fake`, `usb-host-macos`, `durable-queue`, `schedule-policy` |
| D | `printer-dialect`, `usb-printer-class`, `print-document` |
| E | `brother-ql-raster`, `label-barcode`, `print-plan` |
| F | `print-session` and the device-stack simulation, `print-discovery` |
| G | `brother-ql-driver`, then `print-cli` (direct mode), which depends on it |
| H | `print-queue`, the lifecycle tracker (DQ04), then `print-cli` queue mode |
| I | `print-pool` |
| J | `usb-host-stack`, `usb-hcd-fake`, `usb-host-linux` |
| K | `halftone`, image source, encoded pass-through |

| Milestone | Demonstrates |
|---|---|
| 1 | a label with text **and a barcode** printed on the QL-800 through our own USB stack on macOS, events shown in the terminal, the code read back by a scanner |
| 2 | durable queue, idempotency, priority scheduling and lifecycle tracking: a process killed mid-job leaves the job in doubt, not reprinted; a repeated submit with the same key prints once; an urgent job submitted after a normal one is printed first, and `reprioritize` changes the order; a scan confirms a stage |
| 3 | several printers through the pool, with priority ordering end to end |
| 4 | the simulated printer enumerated by our own USB stack over a fake host controller |
| 5 | the box serves other computers: OS-managed Ethernet and Wi-Fi, listeners bound per bearer (DIO07) |
| 6 | stream requests over a cable (DIO07) |

Images, halftoning, office printers and general pages follow.

Milestone 1 does not wait for the durable or placement crates.

## Decisions and defaults

The confirmation rule above is **decided**. The other rows are each a **default,
pending confirmation**.

| Question | Default |
|---|---|
| a device that can only report `Sent` | **decided**: the job awaits confirmation (`Required`, the default); a ticket may opt in to `AutoAcceptSent`, recorded as `Assumed` |
| device error part way through a job | **decided**: `InDoubt`; a person resolves it and nothing reprints it automatically. An opt-in may be considered later only for a device that can prove zero output was produced |
| an in-doubt job | blocks its device lane (`on_in_doubt: Block`); `Continue` is available |
| second printer languages | ESC/POS, ZPL and IPP/PWG specified on paper before `printer-model` and `printer-dialect` freeze; no second hardware target chosen |
| first bare-metal host controller | MAX3421E (specified only); DWC2 second |
| content priority and milestone order | **decided**: as above |
| Windows | specified only; PRN24 to print through a driver; a native build later (USB04) |

## Divergences from the plan

The plan file is kept as written.

| Plan or first draft | These specifications | Why |
|---|---|---|
| one printer, one transport | any printer, media and transport; USB built first | requirement |
| a page is a packed 1-bit bitmap | device-independent pages; several pixel layouts; streaming rows | colour, grey, documents and small boards |
| `Printer<Dialect, Transport>` | job-level `PrintDevice`, with a shared session for byte-stream dialects | IPP is not a byte pipe |
| one byte transport | `ByteLink`, `PacketLink`, `Connector` | BLE and interrupt transfers have packets |
| three outcomes | `Printed`, `Sent`, `Failed`, `InDoubt` | some devices cannot confirm completion |
| status is a return value | observer infrastructure on a generic bounded event hub | requirement |
| USB only through OS backends | two seams, with our own enumeration stack over a host-controller trait | requirement: USB without an OS |
| `InDoubt` held in memory | generic durable log, idempotency store and durable queue first, print queue above | requirement: make unreliable devices reliable |
| text first; general content | barcode labels first | priority |
| done when sent | every job is confirmed; later stages are tracked generically (DQ04) | requirement |
| no idempotency | idempotency as its own reusable primitive | retries must not print twice |
| one device | placement crates and `print-pool` | a deployment with several printers |
| FIFO order | priority, deadlines and reprioritisation through a generic ordering policy | requirement |
| absolute deadlines on `wall_clock::Instant` | `mono-clock` ticks; `wall-clock` unchanged | wall time can jump |
| program `print-hello` | `print-cli` | the goal is to print anything |
| network access is one TCP link | bearers, endpoints, route policy and protocols separated (DIO07) | requirement: talk to other computers over any bearer |
| the box and its observers are always connected | bearer-independent protocols (DIO07) | requirement |

## Out of scope

Outline fonts (later, behind the TXT00 trio), a path rasteriser (P2D08 has no
crate, so vector output is limited to what PRN01 lists), network, Bluetooth ([BT00](BT00-bluetooth-overview.md)) and serial
link implementations, second printer languages in code, colour output, a Windows
implementation, the network printer servers of PRN24 in code, multi-host queues,
and switching a device's mode on its behalf.
