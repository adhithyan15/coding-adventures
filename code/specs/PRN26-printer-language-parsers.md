# PRN26 — Printer command languages: lexers, parsers and validators

| Field | Value |
|---|---|
| Crates | `command-stream`; one `*-lang` crate per language family |
| Layer | L4 side modules: used by drivers, fakes and tools; see [Where it sits](#where-it-sits) |
| Parent | [PRN00](PRN00-composable-print-stack.md). Uses [PRN01](PRN01-print-raster-and-paint-vm-raster.md) rasters, DIO00 `fault-plan` |
| Status | `command-stream` and `brother-ql-lang` built; the rest specified only. Per-language status in [the table](#languages) |
| `no_std` | `command-stream`, `brother-ql-lang`, `esc-pos-lang`: `no_std + alloc`. Text languages: see [the toolchain limit](#what-the-toolchain-can-and-cannot-do) |

## Why

A printer does what the bytes say, not what the encoder meant. A parser that was
written independently of the encoder is a second opinion on every job. One set of
parsers serves six uses:

| # | Use | What it needs |
|---|---|---|
| 1 | validate every job before it is sent | strict mode, device limits, typed errors |
| 2 | fake printers: decide what was "printed", fault at command boundaries | incremental parsing, raster reassembly |
| 3 | status replies as validated structures | reply framers and field checks |
| 4 | hostile input | total, bounded, fuzzed, round-trip properties |
| 5 | decode a captured stream into a command listing | lenient mode, resynchronisation, spans |
| 6 | convert between dialects (future) | a typed AST; [specified only](#translation-specified-only) |

This is defence in depth, not proof that a label is right: a job can be well
formed and still say the wrong thing.

## Languages

| Language | Crate | Kind | Parsed by | Status | Order |
|---|---|---|---|---|---|
| Brother QL raster (an ESC/P raster subset) | `brother-ql-lang` | binary | command table | **build** | 1 |
| ESC/POS | `esc-pos-lang` | binary with text runs | command table | **build** | 2 |
| ZPL II | `zpl-lang` | text, with optional binary payloads | segmenter + grammar | specified only | 3 |
| TSPL / TSPL2 | `tspl-lang` | lines, with binary payloads | segmenter + grammar | specified only | 4 |
| EPL2 | `epl2-lang` | lines, with binary payloads | segmenter + grammar | specified only | 5 |
| PCL 5 raster subset, PCL XL (PCL 6) subset | `pcl-lang` | binary | command tables (two) | specified only | 6 |
| PostScript | `postscript-scan` | a programming language | no parser; a comment scanner | specified only | 7 |
| IPP | none here | a request/response protocol, not a page language | see [PRN24](PRN24-print-server-protocols.md), [PRN22](PRN22-pwg-raster-and-ipp-driver.md) | — | — |

"Build" is this specification's proposal; the wave is the integrator's decision.

## What the toolchain can and cannot do

The repository's preference is that a language is defined by `.tokens` and
`.grammar` files under `code/grammars/<language>/`, compiled to Rust
([compiled-embedded-grammars.md](compiled-embedded-grammars.md)) and run by the
shared `lexer` and `parser` crates, with no hand-written lexer or parser. What
those crates are today (read from the source):

| Fact | Consequence here |
|---|---|
| `GrammarLexer` takes `&str` | arbitrary bytes cannot be given to it directly |
| patterns are regular expressions; there is no "the next *n* bytes" | a length-prefixed payload cannot be tokenised: its end is a number read earlier, not a pattern |
| the parser consumes a complete token vector | no incremental parse of a live stream |
| `grammar-tools`, `lexer`, `parser` use `std` (`HashMap`, `regex` with default features) | a crate that uses them is not `no_std` today |
| `GrammarParser` recursion depth is unlimited unless `with_max_depth` is called | every use here must call it |
| `tokenize_with_ranges` returns byte spans under `LexicalLimits` | use it, never unbounded `tokenize`, on untrusted input |
| F10 declarative `transitions:` switch lexer modes | ZPL and TSPL free-text fields need no host callback |

So:

- **Binary, length-prefixed languages (QL, ESC/POS, PCL, PCL XL) do not fit a
  token grammar.** Forcing them in would mean hex-expanding the stream and then
  doing all the length checks in host code anyway. The narrow alternative is a
  **declarative command table** read by one generic engine (`command-stream`).
  The language is still data, not code.
- **Text languages (ZPL, TSPL, EPL2) fit token grammars**, after one small
  table-driven *segmenter* has cut out binary payloads.
- Making `grammar-tools`, `lexer` and `parser` `no_std + alloc` is a possible
  later work item, not part of this effort. Until then `zpl-lang`, `tspl-lang`
  and `epl2-lang` are `std`. Neither crate to be built first is affected.

## `command-stream`

> **Amended.** `command-stream` is general-purpose and specified in
> [BIN00](BIN00-command-stream.md), which wins where the sketch below differs:
> command fields are a `Record`, the node type is the engine's own, parsing is a
> push API with a sink (no `CommandStream` trait), rule ids are short strings,
> and `FaultingValidator` takes its faults as a closure, so `command-stream`
> does not depend on `fault-plan` (BIN00).

Generic. It knows no printer. Dependencies: none (dev: `test-bootstrap`; the
faulting validator is behind feature `testing`). Capabilities: none.
`#![forbid(unsafe_code)]`.

### Command tables

A table is `const` Rust data. It is the whole definition of a binary language.

```rust
pub struct CommandSpec {
    pub id: CommandId,               // u16, unique in its table
    pub name: &'static str,          // for listings
    pub prefix: &'static [u8],       // fixed leading bytes, matched longest first
    pub fields: &'static [Field],    // fixed-size parameters after the prefix
    pub payload: Payload,
    pub class: Class,                // Control | Raster | Text | RealTime | Status | Feed | End
}
pub struct Field { pub name: &'static str, pub kind: FieldKind, pub allowed: Range }
pub enum FieldKind { U8, U16Le, U32Le, Const(u8), Flags(u8 /* defined bits */) }
pub enum Payload {
    None,
    LenFrom { field: u8 },                       // QL raster: 67 00 n
    Product { a: u8, b: u8 },                    // GS v 0: (xL xH) * (yL yH)
    PrefixedBlock,                               // pL pH then that many bytes
    Until { terminator: u8, max: u32 },
    Repeat { byte: u8 },                         // a run, e.g. invalidate zeros
}
pub struct Table { pub commands: &'static [CommandSpec], pub text: TextPolicy, pub limits: Limits }
pub enum TextPolicy { Forbidden, Runs }          // bytes matching no prefix
```

A test checks every table: unique ids, no two identical prefixes, field indexes
in range, every length bounded.

### The common trait

```rust
pub struct Span { pub start: u64, pub len: u64 }
pub struct Command<'a> { pub id: CommandId, pub span: Span,
                         pub fields: Fields, pub payload: &'a [u8] }

pub trait CommandStream {
    type Node<'a>;                              // the language's AST node
    /// Returns the next node, or `NeedMore` with nothing consumed.
    fn next<'a>(&mut self, input: &'a [u8]) -> Result<Parsed<Self::Node<'a>>, ParseError>;
    /// Call at end of input: an open command or open page is an error.
    fn finish(&mut self) -> Result<(), ParseError>;
}
pub enum Parsed<N> { Node { consumed: usize, node: N }, NeedMore }

/// What drivers consume. Object safe.
pub trait JobValidator {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError>;
    fn finish(&mut self) -> Result<JobSummary, ValidationError>;
    fn reset(&mut self);
}

pub struct JobSummary { pub pages: u32, pub raster_lines: u64, pub bytes: u64,
                        pub media_checked: bool }
pub struct ParseError { pub at: u64, pub kind: ParseKind }
pub enum ParseKind { UnknownCommand, Truncated, LengthTooLarge { declared: u64, max: u64 },
                     BadField { command: CommandId, field: u8 }, BadNumber, Unterminated,
                     TooDeep, TooManyNodes, Lexical }
pub struct ValidationError { pub at: u64, pub command_index: u32, pub rule: RuleId,
                             pub cause: Option<ParseKind> }
```

An error carries offsets, identifiers and numbers, **never payload bytes**, so it
is safe to log. A validator that has failed stays failed until `reset`.

### Order rules

Which command may follow which is also data: a transition table
`(state, command id) -> state`, plus named checks at transitions (counts,
media). An absent pair is `WrongOrder`. No rule is hidden in a `match` inside
the parsing engine.

### Bounds

`Limits { max_command_bytes, max_payload_bytes, max_nodes, max_total_bytes }`.
A declared length above its bound fails when the header is read, before any
allocation. Arithmetic is checked. The engine borrows payloads and buffers at
most one incomplete command; a validator keeps counters, not the job. There is
no recursion.

### Two modes

| | Strict (validate) | Lenient (capture, analysis) |
|---|---|---|
| unknown bytes | error | `Opaque { span }`, then resynchronise |
| wrong order, bad value | error | noted on the node, parsing continues |
| text in a raster job | error | `Text` node |

After an unknown binary command its length is unknown, so lenient resynchronisation
is a guess: the parser scans for the next prefix and marks what follows
`low_confidence` until a known sequence has parsed. Strict mode never guesses.

## Validate before send

### Contract

1. The validator is written against the public reference and observed bytes,
   **independently of the encoder**. It shares no table, helper or constant with
   the encoder, and `*-lang` crates do not depend on encoder code. Otherwise one
   mistake passes both.
2. It is a required constructor parameter of `print-session`. There is no
   default that accepts everything; a permissive one exists only under feature
   `testing`.
3. A job that fails is **never sent**: `FailureKind::Rejected`,
   `effect_started = false`.

```rust
pub struct Expectations {
    pub model: ModelLimits,                 // head width, line bytes, line count range
    pub loaded: Option<LoadedMediaCheck>,   // from the status reply; None if unreadable
    pub pages: u32,                         // page_count x copies
}
pub trait ValidatorFactory {
    type Validator: JobValidator;
    fn for_job(&self, expect: &Expectations) -> Result<Self::Validator, ValidationError>;
}
```

**As built in `printer-dialect` ([PRN03](PRN03-printer-dialect.md)):** the
shared `Expectations` differs from the listing above. It is `pages`,
`raster_lines: Option<u64>` and `loaded_width_mm: Option<u8>`. It has no
`model`: limits of one printer model belong to that language's gate, which the
application constructs. `expectations` also takes the `JobTicket`, for copies.

### Streaming without a whole-job buffer

[PRN03](PRN03-printer-dialect.md) encoders never hold a whole job. So:

| Pass | When | Effect of a failure |
|---|---|---|
| dry run | after preflight's status query: `begin_job`, encode everything into the validator, write nothing | `Rejected`; **not one job byte was sent** |
| gate | while sending: each chunk is pushed into a fresh validator *before* it is written; `finish` before the job counts as sent | the chunk is not written; if earlier bytes went out, `InDoubt(Encoder)` |

The dry run works because pages can be opened again (PRN02). The gate catches a
source or encoder that produces different output the second time. Its guarantee
is weaker and is stated as such: it stops the bad chunk, not the chunks before
it. The QL encoder can print while data arrives, hence `InDoubt`. Cost: each
page is rendered to device rows twice; pages are already rasters, so this is
encoding time only.

Status queries the session inserts between commands are not job bytes and do
not pass through the job validator; they are literals with their own tests.

### Required amendments to other specs (not edited here)

| Spec | Change |
|---|---|
| PRN05 | `Session::new` takes a `ValidatorFactory`; preflight gains a dry-run step after step 4; the send loop gates each chunk; new property "no byte of a rejected job reaches the link" |
| PRN03 | `StreamDialect` gains `fn expectations(&self, header, media, ticket) -> Expectations` |
| PRN04 | `QlDecoder` and the status codec are implemented in `brother-ql-lang` and re-exported; its `DecodeError` variants map to rule ids |
| PRN20, PRN21 | decoders in their property tables come from the `-lang` crates |

## Fake printers and golden images

A fake feeds the **real byte stream** to the strict parser and
applies each node to a small machine that accumulates rows. A completed page is
a `Raster` ([PRN01](PRN01-print-raster-and-paint-vm-raster.md)) compared in
golden tests (encoded as an image by the test, not by the crate). Each node is a
fault point:

```rust
pub enum CommandEffect { Disconnect, Reject, Ignore, Stall, ErrorStatus(u8),
                         PowerOff, CorruptPayload { at: u32 } }
// consulted as FaultPlan<CommandId, CommandEffect> before each node is applied
```

For native text and barcode commands (ZPL `^A`, `^BC`; TSPL `TEXT`, `BARCODE`;
ESC/POS text) a fake cannot reproduce the printer's fonts. It records the
command and draws nothing; a golden image containing one is marked incomplete.
It never draws an approximation that could be taken for the real output.

## Status replies

Each reply has a framer (consumes at least one byte on rejection, like DI-P3)
and a typed, validated structure. Verdicts stay in the dialect crates.

| Language | Reply | Structure | Checks | Evidence |
|---|---|---|---|---|
| QL | 32 bytes `80 20 42 …` | `QlStatus` (PRN04) | length, offsets 0..2; unknown values preserved | idle reply **observed**; error replies unverified |
| ESC/POS | `DLE EOT n`: one unlabelled byte | `RealTime { query, bits }` | `b & 0x93 == 0x12`; query supplied by caller | unverified |
| ESC/POS | automatic status, 4 bytes | `Automatic([u8; 4])` | first byte `b & 0x93 == 0x10` | unverified |
| ZPL | `~HS`: three `STX … ETX CR LF` strings | `HostStatus` | field counts, numeric ranges | unverified |
| TSPL | `ESC ! ?`: one flag byte | `ImmediateStatus` | defined bits | unverified |
| EPL2 | error and status responses | `EplStatus` | to be read from the reference | unverified |
| PCL | PJL `@PJL USTATUS` / `INFO` text ending in form feed | `PjlReport` | bounded lines and keys | unverified |

Fixed-record replies are described by field tables, not grammars: they are a few
positional fields.

## Language: Brother QL raster (build, first)

Sources: observations on a real QL-800 and Brother's *Raster Command Reference
QL-800/810W/820NWB* v1.01, as recorded in [PRN04](PRN04-brother-ql-raster.md),
which holds the byte-level tables. Table only; no grammar.

**Lexical structure**: a sequence of commands, no separators. Numbers little
endian. `00` outside a command is an invalidate run.

| Command | Prefix | Fields / payload |
|---|---|---|
| Invalidate | `00` | `Repeat` |
| Initialize | `1B 40` | |
| StatusRequest | `1B 69 53` | |
| SwitchMode | `1B 69 61` | mode, only `01` accepted |
| NotifyMode | `1B 69 21` | u8 |
| PrintInfo | `1B 69 7A` | flags, type, width, length, lines u32, page, zero |
| VariousMode | `1B 69 4D` | flags |
| CutEvery | `1B 69 41` | u8 |
| ExpandedMode | `1B 69 4B` | flags |
| Margin | `1B 69 64` | u16 |
| Compression | `4D` | u8 |
| ZeroLine | `5A` | |
| RasterLine | `67 00` | n; `LenFrom(n)` |
| Print / PrintFeed | `0C` / `1A` | class `End` |

**AST**: `Job { invalidate, pages: [Page { info, various, cut_every, expanded,
margin, lines }] }`. It holds only what a job may choose: the line count, page
number, mode switch and `0C`/`1A` are derived by the writer, so a tree cannot
contradict itself. The validator streams and never builds it; `Job::parse` does,
under the same rules (without the page count and loaded tape, which only the
application knows), and `Job::write` returns only bytes `Job::parse` accepts.

**Model limits**: line bytes, line count range, margin range, invalidate range,
most pages in a job (QL-800: 4096 zeros, 999 pages; both enforced by reader and
writer) and the tape table are a `ModelLimits` value the caller passes in
(`Expectations.model`, `Job::parse`, `Job::write`, `QlDecoder::new`). The numbers
in the table below are the QL-800's. Limits that contradict themselves are
refused (`QL-MODEL`).

**Order**: `Invalidate → Initialize → (SwitchMode 01 → PrintInfo → VariousMode →
CutEvery? → ExpandedMode → Margin → RasterLine+ → (Print | PrintFeed))+`.

| Rule (QL-800, strict) | |
|---|---|
| QL-V1 | at least 400 invalidate bytes, then `ESC @`, before anything else |
| QL-V2 | information line count equals the raster lines that follow |
| QL-V3 | every raster line is 90 bytes; pins outside the print area of the declared width are 0 |
| QL-V4 | 150 to 11,811 lines per continuous page |
| QL-V5 | declared type and width match the loaded media from status (`0A` and `4A` both mean continuous); length 0 for continuous. As built: only continuous jobs pass, and `Expectations.loaded` carries the status reply's media type and width together, so loaded die-cut labels of the same width are refused. With no loaded media, the print-information validity flags must include type and width (`06`), or nothing would check the width |
| QL-V6 | page number field 0 for the first page, 1 after |
| QL-V7 | non-final pages end `0C`, the final page `1A`, nothing follows it |
| QL-V8 | page count equals pages x copies |
| QL-V9 | margin 35 to 1500; `CutEvery` only with auto cut on |
| QL-V10 | no `Compression`, `ZeroLine` (unsupported by this model), `NotifyMode` (could silence completion) or `StatusRequest` inside a job |
| QL-V11 | no byte outside a command |

The QL-800 job verified on hardware is the positive fixture; each rule has a
negative fixture one edit away from it. Rules about widths other than 62 mm and
about multi-page jobs are unverified.

**Fuzz**: parser on arbitrary and mutated jobs with random chunking; status
parser.

## Language: ESC/POS (build, second)

Source: Epson's public ESC/POS command reference. Every value is **unverified**
on hardware; clones implement subsets, so the model profile lists the commands
a device accepts and anything else is rejected.

**Lexical structure**: commands start `ESC` (`1B`), `GS` (`1D`), `FS` (`1C`),
`DLE` (`10`) or are single control bytes; other bytes are text in the current
code page.

| Command | Prefix | Fields / payload |
|---|---|---|
| Init | `1B 40` | |
| LineFeed | `0A` | |
| FeedLines / FeedDots | `1B 64` / `1B 4A` | u8 |
| RasterImage | `1D 76 30` | m, xL xH, yL yH; `Product` |
| Cut | `1D 56` | m, and n for feed-and-cut forms (two table rows) |
| RealTimeStatus | `10 04` | n in 1..=4 |
| AutoStatus | `1D 61` | u8 |
| TransmitStatus | `1D 72` | u8 |
| ExtendedGroup | `1D 28` | letter, then `PrefixedBlock` |

**AST**: `Vec` of nodes `Init | Text | Feed | Raster { mode, width_bytes, height,
data } | Cut | Status | Extended`.

**Validation (strict raster job)**: starts with `Init`; width in bytes times 8 at
most the head dots; bands at most 255 rows; band widths equal within a page;
feed and cut only after raster; no text; cut only if the model has a cutter;
`10 04`, `10 05` or `10 14` inside raster data is rejected unless the job first
disabled real-time commands, because a printer may act on them.

**Fuzz**: parser; `10 04`-bearing payloads; status framers.

## Language: ZPL II (specified only)

Source: Zebra's public ZPL II programming guide. Unverified.

**Lexical structure**: `^XX` format and `~XX` control commands, parameters
separated by commas, field data from `^FD` (or `^FV`) to `^FS`, comments `^FX`.
The `^`, `~` and `,` characters can be redefined (`^CC`, `^CT`, `^CD`), which a
static token file cannot follow: strict mode rejects these, lenient mode
reports them and marks the rest `low_confidence`.

**Segmenter**: cuts the payload of `^GF` types B and C and of download commands
using their declared byte counts, leaving a placeholder. Remaining bytes map one
to one onto `U+0000..U+00FF`, so any code page survives and re-encodes exactly.

**Token sketch** (`code/grammars/zpl2/zpl2.tokens`):

```text
FD      = "^FD"      FS = "^FS"
CARET   = /\^[A-Z][A-Z0-9@]/
TILDE   = /~[A-Z][A-Z0-9]/
COMMA   = ","
PARAM   = /[^,\^~\r\n]+/
# group "field": DATA = /[^\^~]+/ ; transitions: FD -> field, FS -> default
```

`^A0`, `^B3` and similar carry the variant in the command name; the exact token
set is settled from the guide when built.

**Grammar sketch**:

```text
stream  = { label | control } ;
label   = "^XA" { field | command } "^XZ" ;
field   = origin { command } FD [ DATA ] FS ;
command = CARET [ PARAM ] { COMMA [ PARAM ] } ;
```

The grammar is deliberately flat: a `^XA` inside a label is a parse error, not a
nested label. Per-command parameter types and ranges are a table applied to the
tree.

**Validation**: labels closed; `^FD` closed; no nesting; `^GF` total equals
decoded bytes and is a multiple of bytes per row; graphic within `^PW` and the
head; position and quantity ranges; no configuration, storage or deletion
commands (an allow list) in a job.

**Fuzz**: segmenter, lexer+parser, `~HS`; unterminated `^FD`, `^XA`, `^GF`
count larger than the data.

## Language: TSPL / TSPL2 (specified only)

Source: TSC's public TSPL/TSPL2 programming manual. Unverified.

**Lexical structure**: one command per CRLF (or LF) line; a case-insensitive
keyword, comma-separated numbers and quoted strings. `BITMAP
x,y,width,height,mode,` is followed by exactly `width * height` raw bytes, and
`DOWNLOAD` carries file data: both are cut out by the segmenter first.

```text
program = { line NEWLINE } ;
line    = KEYWORD [ argument { COMMA argument } ] ;
argument = NUMBER [ unit ] | STRING | KEYWORD ;
```

**AST**: `Size | Gap | BlackMark | Direction | Cls | Bitmap | Text | Barcode |
Box | Bar | Print { sets, copies } | Other`.

**Validation**: `SIZE` before drawing; `CLS` before the first element; `PRINT`
present and last; bitmap within size and head; no `DOWNLOAD`, `KILL` or `SET`
of persistent configuration in a job.

**Fuzz**: segmenter with lying dimensions (overflow of `width * height`), lexer
and parser, status byte.

## Language: EPL2 (specified only)

Source: the public EPL2 programming guide (published by Zebra). Unverified.

**Lexical structure**: line oriented; short letter commands (`N`, `q`, `Q`, `A`,
`B`, `GW`, `P`), comma-separated parameters, quoted data. `GW x,y,bytes,rows`
is followed by `bytes * rows` raw bytes (segmenter). Grammar has the shape of
TSPL's. **Validation**: `N` first, `P` last, graphic within `q` and `Q`, no
memory or configuration commands. **Fuzz**: as TSPL.

## Language: PCL (specified only)

Sources: HP's public PCL 5 technical reference and PCL XL feature reference.
Unverified.

- **PCL 5 subset**: `ESC` parameterised sequences, where one prefix may carry
  several value/letter pairs (`ESC & l 1 x 2 A`) and lower case continues the
  sequence; `W` commands carry a counted payload. A table of
  `(parameterised char, group char, terminator)` plus one generic number scanner.
  Also the PJL envelope as lines.
- **PCL XL subset**: a tagged binary stack language (data type tags, attribute
  ids, operators, counted arrays, embedded data), with its own byte order chosen
  by the stream header. A separate table; no sharing with PCL 5 beyond the
  engine.
- **AST**: `Reset | PageSetup | Cursor | RasterStart | RasterRow | RasterEnd |
  FormFeed | Pjl | Other`.
- **Validation**: row byte counts, supported compression with bounded
  decompression, raster within the page, job envelope closed, no file-system or
  persistent PJL commands.
- **Fuzz**: parameterised-sequence scanner, decompressors, PJL reports.

## PostScript (specified only; scope limit)

PostScript is a Turing-complete language. Its source can read raw data from
itself (`currentfile`), so even splitting it into tokens cannot be done without
running it. Therefore:

- there is **no PostScript parser, interpreter or validator** in this effort,
  and no claim that a PostScript job was validated;
- `postscript-scan` may later read document structuring comments (`%!PS-Adobe`,
  `%%Pages`, `%%BoundingBox`) as **untrusted hints** for listings;
- it remains pass-through under [PRN23](PRN23-pcl-and-postscript-notes.md), whose
  rule about untrusted documents stands. A driver that requires validation
  refuses it (`Rejected`) unless the application explicitly opts out per job.

Fuzz: the comment scanner only. Source: Adobe's public *PostScript Language
Reference* and structuring conventions.

## Capture analysis

A program subcommand (`print-cli decode --language <name>`; the program owns
file access) reads captured bytes and prints one line per node: offset, name,
fields, payload length, confidence; optionally writes reassembled rasters.

- Input is the concatenated outbound bytes of a transfer or socket. Extracting
  them from a capture-file format is out of scope.
- Captures can contain printed personal content and device identifiers.
  Listings omit payloads and text by default; captures are not committed.
- Unknown commands are the point: they are listed with their surrounding bytes
  (only with an explicit flag) so that a table row can be proposed. A row learned
  this way is marked unverified until tried on a device.

## Round trip

Each `*-lang` crate has a **canonical writer** from AST to bytes, used by tests
and tools, never by the production encoders.

- `parse(write(ast)) == ast` for every valid AST;
- `write(parse(bytes)) == bytes` for every *canonical* stream. Text languages
  have non-canonical forms (spacing, letter case, omitted defaults, comments)
  that parse to the same AST and are not reproduced byte for byte.

## Translation (specified only)

A translator maps one AST to another. The safe pivot is the raster: parse,
reassemble pages, hand them to the other dialect's encoder. Native text and
barcode commands depend on printer fonts and barcode engines, so translating
them returns `Untranslatable { command }` and never silently drops or
approximates. No crate is planned.

## Where it sits

```text
 L4 driver    print-session<Dialect, Link, ValidatorFactory>      print-cli decode
                        |  JobValidator                                 |
              brother-ql-lang | esc-pos-lang | zpl-lang | ...  <--------+---- fakes (USB03)
                        |                               |
                  command-stream            lexer, parser, grammar-tools (text languages)
```

Dependency rules:

1. `command-stream` depends on nothing in this stack.
2. `*-lang` crates depend on `command-stream`, `print-raster`, and (text
   languages) the grammar crates. Not on `printer-model`, `printer-dialect`, any
   encoder, link, USB, text-rendering or font crate.
3. Dialect crates may re-export status codecs and decoders from their `-lang`
   crate; no encoder calls a `-lang` writer or table.
4. `print-session` sees only `command-stream` traits; the application picks the
   language crate.
5. `required_capabilities.json` is `[]` for all of them.
6. **No layer gets a free pass**: whoever calls a validator or parser is tested
   against one that fails.

## Failure injection and fault matrix

`command-stream` feature `testing`:

```rust
pub enum ValidatorOp { ForJob, Push, Finish }
pub enum ValidatorEffect { Reject(RuleId), RejectAfter { bytes: u64 }, AcceptEverything }
pub struct FaultingValidator<V, F> { inner: V, faults: F }
// F: FnMut(ValidatorOp) -> Option<ValidatorEffect>, for example |op| plan.next(op)
```

Every row injects the fault, asserts the handling, then **recovers**: the parser
or session is reset and a clean job on the same instance succeeds.

| Fault | Injected by | Handling |
|---|---|---|
| truncated stream, every offset | cut fixture | `NeedMore` then `Truncated` at `finish`; fake prints nothing |
| oversized length field | edit length | `LengthTooLarge` at the header; no allocation |
| unknown command | splice bytes | strict: error; lenient: `Opaque`, resynchronise |
| wrong order | reorder nodes | `WrongOrder` |
| raster count mismatch | edit header or drop a line | QL-V2; nothing sent |
| media mismatch | status fixture | QL-V5; nothing sent |
| nested or unterminated ZPL construct | second `^XA`; missing `^FS`, `^XZ` | parse error, `Unterminated` |
| payload containing command bytes | crafted raster | consumed by length; ESC/POS real-time rule rejects |
| binary noise | seeded random | typed error or `Opaque`, no panic, bounded steps |
| status reply garbage or split | scripted link | framer consumes at least 1 byte; session follows PRN05 (`InDoubt(BadStatus)` while a job runs) |
| validator rejects in dry run | `FaultingValidator` | `Rejected`, link saw no job byte |
| validator fails mid-send | `RejectAfter` | chunk not written, `InDoubt(Encoder)`, no retry |
| validator wrongly accepts | `AcceptEverything` with a bad job | the fake printer's own strict parser refuses the page |
| fault at a command boundary | `FaultPlan<CommandId, _>` | documented status or link error; no partial page counted as printed |

A seeded simulation combines these with the link faults of PRN05's device-stack
simulation; its invariants SIM-1 to SIM-7 stay in force, plus: no byte of a
rejected job reaches the link.

## Properties

| ID | Property | Mutant it kills |
|---|---|---|
| CS-P1 | any chunking of a stream gives the same nodes and errors | assumes a whole command per chunk |
| CS-P2 | no input panics; consumed never exceeds input; errors make progress | returns 0 on rejection |
| CS-P3 | a declared length above its bound fails before buffering | checks after allocation |
| CS-P4 | spans are contiguous and cover the input | skips unknown bytes silently |
| CS-P5 | longest prefix wins | takes the first table row |
| LG-P1 | `parse(write(ast)) == ast` | writer drops a flag |
| LG-P2 | `write(parse(b)) == b` for canonical `b` | byte order swapped |
| LG-P3 | every encoder output for a valid job passes strict validation | validator and encoder disagree on padding |
| LG-P4 | every single-edit corruption of the fixed fixtures that changes a checked quantity is rejected | a rule compares a value with itself |
| LG-P5 | a failed validator stays failed until reset | next push succeeds |

`brother-ql-lang` adds QL-P8 (a decoded page holds no more lines than it
declared; mutant: stores extra lines), QL-P9 (the injected model decides;
mutant: a built-in one) and QL-P10 (status error bytes keep their places;
mutant: swapped). QL-P1 and QL-P2 (PRN04) are tested there for the decoding
half. LG-P3 is **not discharged** by `brother-ql-lang`: it needs an encoder and
belongs to the encoder's crate (see the divergence note in
[PRN04](PRN04-brother-ql-raster.md)).

## Tests, fuzz, proofs, coverage

- Positive fixtures are literal bytes (the verified QL job), not encoder output.
- E4 targets: the table engine with generated tables and bytes; each language
  parser and validator; segmenters; status framers; grammar-based parsing of
  arbitrary strings. Default PRN00 budgets (10,000 iterations, 4 KiB, 1 MiB,
  1,000,000 steps); parsers also 64 KiB.
- Hostile: all 256 first bytes; length fields at maximum; a 400 MiB declared
  product; deeply repeated openers; empty input.
- E5 candidates: prefix uniqueness and length arithmetic (Warrant, else
  exhaustive, labelled); the order table has no unintended accepting path
  (exhaustive over states x commands). Grammar-driven parsing is
  `not-yet-provable`.
- Coverage 95%; capability checks as in PRN00.

## Build order

1. `command-stream` with the test validator and fault hooks.
2. `brother-ql-lang` (with the status codec and decoder of PRN04).
3. Wire the gate into `print-session`; use the parser in the USB03 fake.
4. `print-cli decode` for QL.
5. `esc-pos-lang`.
6. Later, on demand: ZPL, TSPL, EPL2, PCL, `postscript-scan`.

## Open questions (defaults, pending confirmation)

1. Is there ever a per-job validation bypass? Default: none for QL and ESC/POS; an
   explicit opt-out only for pass-through documents.
2. Dry run doubles encoding work. Default: keep it; a board too small for it
   would need its own decision.
3. Make the grammar crates `no_std`? Default: not until a `no_std` target needs a
   text language.
4. Should ZPL, TSPL or EPL2 move ahead of ESC/POS? Default: no.
