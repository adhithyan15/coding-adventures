# PRN08 — print-plan

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on PRN01, PRN02, PRN06,
PRN07, PRN13, IMG10. Default budgets, the verification bar and the property API
are in PRN00.

## Purpose and layer

Chooses which input form of a driver a page can reach, checks that its barcodes
will scan on that device, lists the conversion steps, and runs them. Layer L5. It
is the only crate that knows both content and driver capabilities. It opens no
device and sends no bytes.

`std`, `#![forbid(unsafe_code)]`. Dependencies: `printer-model`,
`print-document`, `print-media`, `print-raster`, `paint-vm-raster`,
`label-barcode`, `halftone` (with image input), `bitmap-font`. Capabilities:
none. Status: **build**, milestone 1 (scene to `Mono1`, symbol checks, raster
pass-through); halftoning, images and encoded pass-through later.

## What it needs from `printer-model` (PRN02)

```rust
pub enum InputForm {
    Raster(RasterAccept),       // layouts, resolutions, maximum width and length in pixels
    Document(DocumentFormat),   // sent as is
    Native(NativeFeatures),     // device fonts and barcodes (specified only; never chosen yet)
}
pub struct PrinterCapabilities {
    pub inputs: Vec<InputForm>,   // the driver's preference order
    pub media: MediaSupport,      // supported media, the loaded one if known, and for each
                                  //   (media, resolution) the driver's ResolvedMedia
    pub features: FeatureSet,     // cut, duplex, native copies, colour modes, qualities
    pub status_model: StatusModel,
}
```

PRN02 is authoritative for the fields. `MediaSupport` carries one
`ResolvedMedia` (PRN06) per supported medium and resolution, because printable
dots and head offsets are device facts, and `MediaSupport::resolve(request)`
lists those that satisfy a request in the driver's preference order.
`select_media` takes the first.

## API

```rust
pub enum Step {
    PassThrough,
    RenderScene(RasterSpec),
    Luma,
    Scale { width: u32, height: u32 },
    Rotate(Rotation),
    Place { width: u32, height: u32 },  // white padding to the printable size; never crops
    Halftone(Method),                   // halftone::Method (IMG10)
    SplitPlanes,
}
pub struct Plan { pub input: usize /* index in caps.inputs */, pub target: Option<ResolvedMedia>, pub steps: Vec<Step> }

pub struct PlanOptions { pub halftone: Method /* FloydSteinberg */, pub fit: FitPolicy /* Refuse */ }
pub enum FitPolicy { Refuse, ShrinkToFit }   // ShrinkToFit: Gray8/Rgb8 raster content only

pub fn select_media(request: &MediaRequest, caps: &PrinterCapabilities) -> Result<ResolvedMedia, PlanError>;

/// Pure: same arguments, same plan. No allocation of page data.
pub fn plan(page: &PageFacts, ticket: &JobTicket, caps: &PrinterCapabilities,
            options: &PlanOptions) -> Result<Plan, PlanError>;
pub struct PageFacts {
    pub content: ContentKind,
    pub media: MediaRequest,
    pub orientation: Orientation,
    pub scene_size: Option<(u32, u32)>,
    pub symbols: Vec<SymbolSpec>,       // PRN13: the barcodes the page will carry
}

pub fn can_satisfy(ticket: &JobTicket, page: &PageFacts, caps: &PrinterCapabilities) -> bool;
    // exactly plan(..., &PlanOptions::default()).is_ok()

pub struct Runner<'f> { /* fonts: &'f dyn FontSet, limits */ }
impl<'f> Runner<'f> {
    pub fn run(&self, plan: &Plan, content: PageContent) -> Result<DevicePage, RunError>;
}
pub enum DevicePage {
    Raster(Box<dyn RowSource>),                           // rows at the printable width
    Encoded { format: DocumentFormat, data: BlobRef },
}

pub enum PlanError {
    MediaUnavailable,        // nothing supported or loaded matches the request
    MediaUnknown,            // Loaded requested and the device reports none
    MediaConflict,           // page and ticket ask for different media or orientation
    UnsupportedSides, UnsupportedColor, UnsupportedQuality, UnsupportedFinishing,
    NoReachableForm,
    TooLarge { width: u32, height: u32, max_width: u32, max_height: Option<u32> },
    Symbol { index: usize, error: SymbolError },   // a barcode cannot be printed scannably here
}
pub enum RunError { PlanMismatch, Render(RasterRenderError), Raster(RasterError), Halftone(HalftoneError) }
```

`DevicePage` feeds the `DeviceJob` that PRN02 defines; the adapter lives with the
caller (`print-cli`, or the `JobMaterializer` a program gives `print-queue`), so
the driver never holds content.

## Negotiation

Both the page and the ticket (PRN02) carry media and orientation. A page's
`Loaded` request defers to the ticket, and `Portrait` on one side defers to the
other; two different specific values are `MediaConflict`.

Take the **first** `InputForm` in the driver's order that the content can reach.

| Content | `Raster` form accepting `Mono1` | `Raster` form accepting `Gray8` or `Rgb8` | `Document(f)` form |
|---|---|---|---|
| scene, no images | `RenderScene(Mono1)` | `RenderScene(Gray8)` | no |
| scene with images | `RenderScene(Gray8)`, `Halftone` | `RenderScene(Gray8)` | no |
| `Mono1` raster | pass, `Rotate`, `Place` | no (never invents grey) | no |
| `Gray8` raster | `Halftone` | pass | no |
| `Rgb8` raster | `Luma`, `Scale`, `Halftone` | pass, or `Luma` | no |
| `Planes1` raster | no | no | no, unless the form accepts `Planes1` |
| encoded `g` | no | no | `PassThrough` when `f == g` |

Rules:

1. `ColorMode` on the ticket is a requirement. A colour request on a device that
   cannot print the colorants is `UnsupportedColor`. An explicitly monochrome
   request allows `Luma`. An automatic request uses what the device has.
2. Two-colour media (`BlackRed`) with colour content plans
   `RenderScene(Rgb8)` or the `Rgb8` raster, then `SplitPlanes`. Specified only,
   because neither `Rgb8` rendering nor `Planes1` output is built.
3. **No silent downgrade.** No reachable form is `NoReachableForm`; an unmet
   ticket setting is its own error. Nothing is dropped from the ticket.
4. **Barcodes.** For each entry of `symbols`, `label_barcode::fit` (PRN13) is run
   with `RepoEncoder` against the chosen `ResolvedMedia`, over its whole safe
   area; failure is `PlanError::Symbol`. This runs
   in `can_satisfy`, so a pool never gives a label to a device whose resolution
   or width cannot carry its code. A page with symbols may not plan `Scale` or
   `Halftone` over them: an image-bearing scene with symbols renders the symbols
   **after** halftoning the images (specified, built with image input); until
   then that combination is `NoReachableForm`.
5. **Size.** A scene is authored in device pixels for the chosen
   `ResolvedMedia`; the content source asks `select_media` first. A page larger
   than the printable area is `TooLarge`, unless `FitPolicy::ShrinkToFit` and
   the content is a grey or colour raster, which adds `Scale` with the aspect
   ratio kept. Nothing is ever cropped. Shorter continuous pages are padded by
   the dialect to its minimum length (PRN04).
6. **Orientation** adds `Rotate` (quarter turns) for rasters. A scene is rendered
   then rotated.
7. **Resolution.** The target resolution is the `ResolvedMedia`'s. A raster whose
   resolution differs is scaled by the ratio per axis, only for `Gray8` and
   `Rgb8` input; a `Mono1` raster of another resolution is `NoReachableForm`.
8. Sides, finishing and quality are checked against `FeatureSet`. Copies are not
   a planning step: the driver or the queue repeats pages.
9. **All-or-nothing before effect.** `run` performs every check that can fail
   (scene validation through `prepare`, sizes, limits) before it returns a row
   source. A row source from `run` fails only if its producer has a bug, so a
   planning problem cannot become an in-doubt job.

## Properties (E3)

| ID | Property | Mutant it must kill |
|---|---|---|
| PL-P1 | the chosen input is the lowest index for which a reference reachability relation holds | takes the last match |
| PL-P2 | applying the steps' type rules to the content yields the form's layout and a width equal to the printable width | `Place` omitted |
| PL-P3 | `plan` is deterministic, and `can_satisfy` agrees with it | ticket ignored by `can_satisfy` |
| PL-P4 | a ticket setting outside `FeatureSet` never yields a plan | colour silently made grey |
| PL-P5 | `run` of a successful plan yields exactly the declared rows with no error | size check deferred to the first row |
| PL-P6 | an image-bearing scene bound for `Mono1` always contains `Halftone` | scene rendered straight to `Mono1` |
| PL-P7 | no plan ever removes marked pixels (decoded output contains the whole input) | crop instead of `TooLarge` |
| PL-P8 | a plan exists only if every symbol fits the target; no plan with symbols contains `Scale` | symbol check skipped by `can_satisfy` |

## Fuzz, hostile, fake, proofs, coverage

- Fuzz: byte-decoded capabilities, tickets and page facts through `plan`; for
  each success run `run` on a small matching page. Default budgets.
- Hostile: empty `inputs`, duplicate forms, zero maximum width, `ResolvedMedia`
  wider than `RasterLimits`, offsets larger than the page, a `RasterAccept` with
  no layout, 10,000 input forms and 10,000 symbols (bounded, linear time).
- Fakes: capability sets are plain values; tests include a mono label device, a
  low-resolution device, a grey device, a PDF-accepting device and a write-only
  device. Failures are injected through a scripted `FontSet`, `ScriptedRows`
  (PRN01) and `MemoryBlobs` (PRN07).
- SAT/Warrant candidates: the reachability table over its finite enums, checked
  by exhaustive test (the domain is small enough to need no solver). Vector and
  generic parts: `not-yet-provable`.
- Test plan: one test per cell of the table and per rule; the content-to-device
  golden test lives in `print-cli`.
- Coverage target: 95% line and branch.

## Divergences from the v2 memo

| Memo | Here | Why |
|---|---|---|
| `plan(content_kind, ticket, caps)` | `plan(page_facts, ticket, caps, options)` | media, orientation, size and barcodes decide the result |
| `can_satisfy(ticket, content_kind, caps)` | takes page facts | the same reason; the pool passes them |
| steps `Scale`, `Rotate` without arguments | carry their targets; adds `Place` | the plan must be checkable without rendering |
| "a scene renders directly to `Mono1`" | scenes with images render `Gray8` then halftone | a threshold would destroy image tone |
| no barcode awareness | symbol fit is a planning check | barcodes are the first content priority |
