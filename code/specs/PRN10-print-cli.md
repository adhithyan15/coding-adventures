# PRN10 — `print-cli`: labels with text and barcodes, direct or queued

| Field | Value |
|---|---|
| Program | `code/programs/rust/print-cli` |
| Layer | application boundary: the only place that picks implementations |
| Parent | [PRN00](PRN00-composable-print-stack.md). Uses PRN02–PRN05, PRN07, PRN08, [PRN09](PRN09-print-queue.md), PRN12, PRN13, [PRN14](PRN14-brother-ql-driver.md), FNT06/FNT07 |
| Status | Build: direct mode in wave G (**milestone 1**), queue mode in wave H (milestone 2, including `--priority` and `reprioritize`) |
| `no_std` | no (`std` program) |

**Milestone 1: a label with a line of text and a barcode, printed on the QL-800
through our USB stack on macOS, scanned successfully, with device events shown
in the terminal.**

## Layout of the program

`lib.rs` holds all logic and takes its services as arguments. `main.rs` is the
only file in the stack that constructs a USB backend, clock, pacer, log medium,
random source or file access.

## Content sources

Text and barcodes come first. Images are later. Full pages and office documents
are specified in PRN07/PRN22 and have lower priority.

```rust
pub enum Block {
    Text    { text: String, scale: u8, align: Align },           // at most 4 KiB per label
    Barcode(SymbolSpec),        // PRN13: symbology, data, human-readable line, size policy
    LabelId { symbology: Symbology /* Code128 (default), QrCode, DataMatrix */ },
}
pub struct LabelSpec { pub blocks: Vec<Block> }                  // 1..=16, stacked top to bottom
impl LabelSpec {
    pub fn encode(&self, out: &mut Vec<u8>);                     // the queue's inline content
    pub fn decode(bytes: &[u8]) -> Result<Self, ContentError>;
    pub fn build(&self, target: &ResolvedMedia, label: Option<LabelId>)
        -> Result<(Page, Vec<SymbolSpec>), ContentError>;        // one Scene page (PRN07)
}
pub enum ContentError {
    Empty, TooLarge,
    UnsupportedCharacters { count: u32, first: Vec<TextPosition> }, // at most 8; never the characters
    Measure,
    Overflow { excess_px: u32 }, Symbol { block: usize, error: SymbolError }, BadEncoding,
}
```

- **Text**: `layout_ir` -> `layout_block` with `TrioMeasurer` over
  `text-bitmap-font` -> `layout_to_paint`. The repo's own text stack; no OS font
  service. A character missing from the font is an error, never a box. The error
  gives the count and the positions (`TextPosition { block: u8, index: u32 }`),
  not the characters, so that label text does not reach logs.
- **Barcodes**: PRN13 `label-barcode`: `fit` against the resolved media, then
  `draw` into the same scene, then `check_clear`. `Symbology` is PRN13's (Code
  128, Code 39, Codabar, ITF, EAN-13, UPC-A, QR, Data Matrix, PDF417, Aztec).
  Module size, quiet zones, rotation and the human-readable line are PRN13's
  rules, checked again by PRN08. A barcode is never scaled, halftoned or
  dithered; one that cannot be printed scannably is an error.
- **LabelId**: the job's identifier (PRN02 `LabelId::to_text`) as a symbol, so a
  later scan can confirm it. EAN-13, UPC-A, ITF and Code 39 are refused for this
  block: the first three cannot carry it, and Code 39 is too wide for it. A
  product barcode and the identifier can sit on one label as two blocks.

The page is rendered to `Mono1` by `paint-vm-raster` (PRN01) under the PRN08
plan, and the result becomes a `DeviceJob` through the program's
`PlannedJob` adapter, which re-runs the plan when a page is reopened for a copy.

## Commands

```text
print-cli print    CONTENT [--media 62] [--copies N] [--no-cut] [--dry-run FILE] [--preview FILE.png]
print-cli submit   CONTENT --key K --queue DIR [--priority N] [--deadline SECONDS-FROM-NOW]
                   [--per-label COUNT] [--accept-sent]
print-cli run      --queue DIR                        # worker loop; prints events
print-cli jobs     --queue DIR
print-cli confirm  --queue DIR (--job ID | --label TEXT) (--printed | --not-printed [--reprint])
                   [--source person|scan|external]
print-cli resolve  --queue DIR --job ID (--retry | --done | --abandon)
print-cli reprioritize --queue DIR --job ID [--priority N] [--deadline SECONDS]
print-cli cancel   --queue DIR --job ID
print-cli status | devices
CONTENT := (--text STR | --barcode SYMBOLOGY:DATA | --label-id[=SYMBOLOGY])+   (kept in order)
common    [--backend fake|macos|linux] [--port LOCATION | --serial-file FILE | --serial S]
```

`--backend` defaults to `fake`; `macos`/`linux` only on that OS. When several
matching printers are attached, one selector is needed: `--port` (the port
location that `devices` lists), `--serial-file` (the first line of a file, at
most 128 bytes) or `--serial`. A serial number given with `--serial` is visible
to other users in process listings and may stay in shell history; the program
says so on stderr and recommends the other two. A serial number is never
echoed.
`--image` exits 2 with "not yet supported". `--per-label COUNT` submits COUNT
single-label jobs with keys `K/0..`, so that each label is confirmed by its own
scan.

`--accept-sent` submits with `confirmation: AutoAcceptSent` (PRN09); without it a
job that was only `Sent` waits for `confirm`. `confirm --source scan` is what a scanner integration calls. It is safe to call
repeatedly.

Direct `print` has no durable record: it reports what the device said and
remembers nothing. `--label-id` is refused there.

| Exit | Meaning |
|---|---|
| 0 | printed (device confirmed), or the command succeeded |
| 1 | failed, not ready, or a confirmation conflict |
| 2 | usage |
| 3 | in doubt: check the output before printing again |
| 4 | content problem |
| 5 | sent but **not confirmed**: check the output |

`submit` exits 0 for a duplicate and says so.

## Services

```rust
pub trait ArtifactSink  { fn write(&mut self, bytes: &[u8]) -> Result<(), SinkError>; }   // one file
pub trait ContentReader { fn read(&mut self, max: usize) -> Result<Vec<u8>, SinkError>; }  // one file
pub struct Services<'a> { /* discoverer, DriverRegistry, link opener, queue medium (one directory),
                             clock, pacer, wall seconds, random bytes,
                             preview / dry-run sinks, serial reader, output */ }
pub fn run(args: &[String], services: &mut Services<'_>) -> ExitStatus;
```

Discovery and driver choice are PRN12's; the program builds the registry with
the factories it links (only `brother-ql-driver`, PRN14, in this effort). A device in
Editor Lite mode prints: *the printer is in Editor Lite (USB disk) mode; turn
Editor Lite off on the printer and try again*.

The queue directory is opened through `record-log-fs` (DQ01). The program is
the `ConfirmedSink` (PRN09): it feeds the DQ04 lifecycle tracker, whose stage
graph the program supplies. It also supplies DQ02's `TimeSource` and
`LanePolicies` (DQ03 `Aging { bypass: 1000 }` unless configured, so that a
higher `--priority` goes first and equal priorities stay in order).

## Capabilities

`main.rs` reads `--queue`, `--preview`, `--dry-run` and `--serial-file` and
builds, for each one given, a handle **attenuated to exactly that path**: the
queue handle reaches only that directory (and its job files), and each sink or
reader only its one file. `lib.rs` receives handles and no path, so it cannot
open anything the user did not name. A test with fake handles checks that each
command uses only the handles its arguments call for.

The queue directory is created 0700 and every file the program writes (log
segments, blobs, previews, dry runs) 0600, whatever the umask; a test runs under
a permissive umask and checks the modes.

The manifest keeps `"*"` targets for `fs` for one reason: it is fixed at build
time and the paths are chosen by the user at run time. The narrowing is done by
the handles above, and the analyzer must show that no file access happens
outside the adapters in `main.rs`.

```json
"capabilities": [
  {"category": "fs", "action": "read",  "target": "*", "justification": "Reads only the queue directory and serial file named on the command line; paths are known only at run time."},
  {"category": "fs", "action": "write", "target": "*", "justification": "Writes only the queue directory, dry-run and preview files named on the command line; paths are known only at run time."},
  {"category": "stdout", "action": "write", "target": "*", "justification": "Prints results and events."},
  {"category": "time", "action": "read",  "target": "*", "justification": "Deadlines and confirmation times."},
  {"category": "time", "action": "sleep", "target": "*", "justification": "Pauses between status polls."}
]
```

The random queue-instance id and USB access are declared by the adapter crates
that provide them; the build's analyzer decides the exact category names.

## Prerequisite in reused crates

The barcode encoder crates currently link OS render backends and OS text
engines. PRN13 specifies the feature gates that remove them; this program needs
them done, and its BUILD checks that neither `skia-safe` nor `text-native` is in
its dependency tree.

## Tests

No hardware in CI. Golden job stream and golden preview PNG under
`tests/golden/` for `--text "Hello World" --barcode code128:HELLO-123`; the job
header and footer equal the hardware-verified bytes of PRN04; the simulated
printer decodes the stream to the preview bitmap; **the preview's barcode rows
are decoded back to the input by a test decoder** (bar-width sampling), so a
rendering error that would not scan fails the test; every exit code through fake
services; queue mode across a simulated crash; argument and `LabelSpec` fuzzing.

| ID | Property | Mutant it kills |
|---|---|---|
| CL-P1 | `LabelSpec::decode(encode(s)) == s` | drops a block's human-readable setting |
| CL-P2 | any supported label reaches the simulated printer unchanged | padding shifts columns |
| CL-P3 | every barcode block's modules are an integer number of dots with quiet zones intact | scales the symbol to fill the width |
| CL-P4 | exit 0 is returned only for a device-confirmed print or a non-print command that succeeded | `Sent` exits 0 |

E4: `LabelSpec::decode` and argument vectors (10,000 iterations, 4 KiB, 8 MiB
heap). Hostile: 17 blocks, data too long for every symbology, a label wider
than the head, NUL bytes. Proofs: none (`not-yet-provable`: composition).
Coverage 95% for `lib.rs`, 80% overall.

**Hardware check for milestone 1**: print the golden label, scan both symbols
with a phone or scanner, and record the result. Until then scannability is
`unverified`.
