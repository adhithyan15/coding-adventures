# PRN07 — print-document

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on P2D00, PRN01, PRN06,
PRN02. Default budgets, the verification bar and the property API are in PRN00.

## Purpose and layer

What is to be printed, before any device is chosen: a sequence of pages, each a
vector scene, a raster, or an already-encoded document. Layer L6, just above the
content line. Nothing here shapes text or talks to a device.

`std`, `#![forbid(unsafe_code)]`. Dependencies: `paint-instructions`,
`print-raster`, `print-media`, `printer-model` (for `DocumentFormat`).
Capabilities: none. Status: **build**, milestone 1 (scene and raster pages); the
stored form for milestone 2; encoded pages later.

Barcodes are not a page kind: `label-barcode` (PRN13) produces integer-aligned
instructions that sit in an ordinary scene beside text.

`JobTicket` (copies, sides, colour, quality, finishing, vendor options) lives in
`printer-model` (PRN02) and holds no content. `DocumentFormat` (PDF,
PostScript, PWG raster, URF, PCL, ...) also lives there, because drivers declare
it. PRN02 gives it a stable MIME string each way (`mime`, `from_mime`).

## Types

```rust
pub enum PageContent {
    Scene(PaintScene),                                    // vectors and glyph runs
    Raster(Raster),                                       // already pixels
    Encoded { format: DocumentFormat, data: BlobRef },    // passed through or converted by the device
}
pub struct Page { pub media: MediaRequest, pub orientation: Orientation, pub content: PageContent }

pub trait PageSource {
    /// Ok(None) ends the document, and every later call returns Ok(None).
    fn next_page(&mut self) -> Result<Option<Page>, SourceError>;
}
pub struct VecPages { /* impl PageSource over a Vec<Page> */ }

pub struct BlobRef { pub digest: [u8; 32], pub len: u64 }  // caller-computed digest; this crate never hashes
pub trait BlobReader {
    /// Ok(0) only at or past `len`.
    fn read_at(&mut self, blob: &BlobRef, offset: u64, out: &mut [u8]) -> Result<usize, BlobError>;
}
pub struct MemoryBlobs { /* bounded map, the fake and the direct-mode store */ }

pub enum ContentKind {
    Scene { has_images: bool, has_color: bool },
    Raster(RasterSpec),
    Encoded(DocumentFormat),
}
pub fn content_kind(content: &PageContent, limits: DocumentLimits) -> Result<ContentKind, SourceError>;

pub struct DocumentLimits {
    pub max_pages: u32,            // 1_000
    pub max_blob_bytes: u64,       // 64 MiB
    pub max_instructions: usize,   // 100_000 per scene
    pub max_depth: u32,            // 64
    pub raster: RasterLimits,
}

pub enum SourceError {
    Empty, TooManyPages, TooLarge, TooDeep, UnsupportedContent,
    Produce(&'static str),         // a source failed; static reason, never content
    Raster(RasterError),
}
pub enum BlobError { Missing, OutOfRange, TooLarge, DigestMismatch, Unverified, Io }
```

- A `PageSource` is pulled one page at a time, so a long document need not fit in
  memory.
- `content_kind` walks a scene with an explicit stack. `has_color` is true when
  any fill, stroke or image pixel is not a grey; an unparsable colour counts as
  colour (the renderer will reject it later). The answer lets the planner choose
  without rendering.
- A blob store verifies `len` and the digest. **Verification is required before
  the first byte of the blob reaches a device, and it fails closed**: the whole
  blob is hashed (with an injected SHA-256) before the job is started; a store
  or consumer that cannot verify refuses the job (`BlobError::Unverified`); and
  the bytes sent are the bytes verified (a held verified copy, or per-chunk
  hashes taken in the verifying pass and checked before each chunk is used). A
  mismatch is `DigestMismatch`, never silently different bytes.

## Stored form

A durable queue must be able to hold a job across a restart. `PaintScene` has no
serialised form in this repository, so **scenes are not stored**. Two choices
are open to an application: store its own source (for example the text and the
barcode data) and build the document when the job is claimed, or render to
raster for known target media before submitting. A `Mono1` raster keeps barcodes
exact. Raster and encoded pages have a stored form:

```text
"PDC1" | page_count u16 | page x page_count
page     = media_request | orientation u8 | kind u8 | body
kind 1   = layout u8 | planes u8 | x_dpi u16 | y_dpi u16 | width u32 | height u32 | rows
kind 2   = mime_len u8 | mime | digest [32] | len u64
media_request = tag u8, then 0 (Loaded) | name | width u32, length u32 (0 = continuous) | full Media
```

All integers little endian; strings are length-prefixed; `full Media` writes
every field of PRN06 in declaration order with a tag byte for each enum. No
trailing bytes.

```rust
pub fn encode(pages: &[Page], limits: DocumentLimits, out: &mut Vec<u8>) -> Result<(), CodecError>;
pub fn decode(bytes: &[u8], limits: DocumentLimits) -> Result<Vec<Page>, CodecError>;
pub enum CodecError {
    SceneNotStorable, BadMagic, Truncated, BadTag, BadValue, TrailingBytes, TooLarge,
    Raster(RasterError), Media(MediaError),
}
```

`decode` checks every declared length against the remaining input before
allocating, and validates media and raster padding. Integrity against torn or
flipped storage is the log's job (DQ00) and the blob digest's, not this format's.
A stored document larger than the queue's payload limit (DQ02) goes to a blob
store and the queue carries a reference; PRN09 decides.

## Properties (E3)

| ID | Property | Mutant it must kill |
|---|---|---|
| DC-P1 | `decode(encode(pages)) == pages` for raster and encoded pages | orientation not written |
| DC-P2 | no truncated prefix of a valid encoding decodes | missing trailing length check |
| DC-P3 | `encode` of any document containing a scene returns `SceneNotStorable` and writes nothing | scene pages skipped |
| DC-P4 | `has_images` and `has_color` equal a recursive reference over generated scenes | children of clips not visited |
| DC-P5 | `VecPages` yields every page once in order, then `None` for ever | last page repeated |
| DC-P6 | `read_at` pieces concatenate to the blob for any chunking | offset ignored |
| DC-P7 | no byte of a blob that fails or lacks verification reaches a device | verifies after the last chunk |

## Fuzz, hostile, fake, proofs, coverage

- Fuzz: `decode` on arbitrary and mutated bytes (default budgets, except 64 KiB
  input); `content_kind` on byte-decoded scenes.
- Hostile: page count 65,535 with no pages, lengths near `u64::MAX`, huge raster
  dimensions with tiny data, unknown tags, scene depth 65, 100,001 instructions,
  unknown MIME string.
- Fakes: `MemoryBlobs` injects from a `FaultPlan` (DIO00): missing blob, short
  read, digest mismatch, I/O error at read n. `ScriptedPages` fails at page n or
  never ends (stopped by `max_pages`).
- SAT/Warrant candidates: none of value beyond the length arithmetic
  (`not-yet-provable` for the codec; the reason is its variable-length loops).
- Test plan: unit tests per variant, golden encoded bytes for one raster page,
  the properties.
- Coverage target: 95% line and branch.

## Divergences from the v2 memo

| Memo | Here | Why |
|---|---|---|
| `Encoded { format, bytes: BlobRef }` | field `data`, with `BlobRef` and `BlobReader` defined here | the reference holds no bytes |
| no stored form | `PDC1` for raster and encoded pages; scenes are not stored | a durable queue needs one, and scenes have no serialisation |
| `ContentKind` used by the planner, not defined | defined here with `content_kind` | the planner needs image and colour facts before rendering |
