# NN — Procedural digits v1 smoke corpus

## Purpose and boundary

This specification defines the first bounded training-data slice for the
human-requested digit corpus in issue #23849. It is an experimental, synthetic
source family intended to exercise ingestion and training code. It is not a
claim of handwriting realism, representative performance, or a held-out
benchmark. The complete requested corpus remains pending.

## First slice

The generator yields exactly 100 records: digits 0 through 9, each with
variants 0 through 9, in digit-major then variant-major order. Every item is
one opaque RGBA PNG, 24 by 24 pixels, no more than 4096 bytes. All records are
TRAIN/smoke data; this slice defines no validation or test partition.

Each record has a stable ID `procedural-digits-v1/digit-{d}/variant-{v}`, an
integer label in [0, 9], PNG bytes, and a SHA-256 digest of those bytes. The
record metadata and pixel bytes are functions only of the versioned constants,
label, and variant. There is no clock, ambient randomness, font, external image,
network, or filesystem access in the reusable generator. The output PNG uses
the repository's PixelContainer and PNG encoder.

## Shapes and variation

Digits are drawn from authored integer-coordinate polylines on the 24 by 24
canvas. No font rendering or traced glyph is permitted. Each shape has a
versioned stroke description. Variants use independently derived SplitMix64
streams keyed by the fixed corpus seed and `(digit, variant)`; the ten
variants receive a fixed, label-independent grid of small translations so each
variant changes position. Stroke width is selected from its independent keyed
stream. Nuisance choices are not consulted from other samples. Every output is opaque, with a constant light background and a
constant dark foreground. Shape definitions and variation ranges are part of
the source and therefore part of the reproducibility contract.

## API and validation

The pure public API yields an immutable record sequence in the order above and
supports looking up or regenerating a record by ID. It returns source payload
bytes separately from any destination writing. The data package itself does
not acquire host filesystem authority. A future export command may be a narrow
application boundary that writes to an explicit caller-selected destination.

Tests must pin count, ordering, label balance, dimensions, opacity, size bound,
fixed known pixel/stroke anchors, repeated-seed byte identity, and independent
source payload identity. Tests must decode output with the repository PNG
codec and check actual cross-label pixel payload collisions. Any future change
to shapes, seed derivation, variation, or encoding is a versioned data change.

## Rights and future work

All strokes in this slice are newly authored simple geometry for this
repository. The dataset example may use CC0-1.0 for those generated outputs;
that declaration is limited to this synthetic slice and is not a completed
corpus rights audit. The requested larger corpus, additional source families,
release packaging, and any split beyond this TRAIN-only smoke group remain
separate work.

## Family allocation checkpoint

The next corpus increment defines a versioned registry of 20 geometry-family
slots and five style slots per family. Whole families are assigned before
record generation: registry positions 0–13 are TRAIN, 14–16 are DEVELOPMENT,
and 17–19 are TEST. With ten labels and ten variants per family/style pair,
the eventual allocation arithmetic is 7,000 / 1,500 / 1,500. Every derivative
inherits its geometry family's split. The registry is allocation metadata; it
does not by itself qualify template geometry, generated outputs, duplicate
rates, or a published corpus. Existing 100-record smoke API and bytes remain
unchanged and remain TRAIN/smoke only.

## Authored geometry checkpoint

All fourteen TRAIN family IDs (`geometry-family-00` through
`geometry-family-13`) bind to complete, newly authored integer centerline tables
for labels 0–9. The geometry API returns immutable nested tuples and can return
a canonical family fingerprint. It emits source geometry only; it does not
expand styles or add records to the 100-row smoke API. Development families 14
and 15 have separate authored bindings. Families 16–19 remain reserved
until their ten-label tables and geometry uniqueness checks are present.
Simple translation, reflection, scaling, or other affine copies do not
create a distinct family.

Family lookup APIs require the canonical family ID length (18 characters)
before scanning the registry or hashing geometry. A wrong-length built-in
string raises `ValueError("invalid-family-id-length")`; non-string values
raise `TypeError`. Length validation must not change valid family lookup or
boolean label rejection.

## Bounded TRAIN style-shard API

The first raster shard binds `geometry-family-00` to style slot `upright` and
produces exactly ten variants for each label. Its stable IDs include family,
style, label, and variant. Parameters are derived deterministically from those
coordinates and a versioned seed; payload bytes retain the centerline source
and selected parameters. Regeneration is one-record bounded, and shard
iteration is lazy. Only pre-authored TRAIN families may render: reserved or
non-TRAIN families fail closed. This is a small generator increment, not a
full corpus qualification or release.

The bounded shard APIs validate exact built-in string type and supported ID
length before style comparison. Each style has a fixed canonical item ID length.
Regeneration validates built-in string type and length before splitting or
numeric conversion. Invalid item lengths raise
`ValueError("invalid-shard-item-id-length")`.

The `forward-slant` pair renders the same family/label/variant as `upright`
using the same source geometry, translation, and effective width. It pads the
24×24 upright RGBA image with three opaque background columns on both sides,
then calls repository IMG04 `affine` with inverse matrix `((1, 0.25, 0.125),
(0, 1, 0))`, nearest interpolation, and opaque background to return 24×24.
Slant IDs and source payloads include the style; upright IDs and bytes remain
unchanged. Style iteration accepts `upright`, `forward-slant`, `backward-slant`,
`narrow`, and `wide`.

Families 03 and 04 add ten complete original digit centerlines each, with
independent topology and point placement. The family registry split remains
unchanged; families outside the authored registry remain reserved.
No style, split, renderer, or generated record change is implied by adding these
source tables.

The paired `backward-slant` style uses the same upright seed, geometry,
translation, width, opaque horizontal padding, nearest IMG04 affine path, and
output size as `forward-slant`, with inverse shear coefficient `-0.25` and
translation `3 + 2.875`. It has a distinct style-bound source payload and
canonical record ID, and does not change upright or forward-slant bytes.

Geometry family 05 adds another complete, original ten-digit TRAIN centerline
table. It is registered before renderer use, has a unique family fingerprint
and literal coordinate anchors, and does not change the split or renderer.

The `narrow` paired style uses the upright source geometry and nuisance stream,
then pads three opaque background columns on both sides and applies IMG04
nearest affine inverse `[[1.25, 0, 0.125], [0, 1, 0]]` to a 24×24 output.
Its six-character style ID and 64-character item ID are distinct, and its
source payload carries a style marker without changing any existing style.

The `wide` paired style uses the same upright source raster and three opaque
background columns of padding on each side. Given left ink column `left` and
inclusive source ink width `n`, use the origin-derived sampling phase
`phase = 2*(left % 5) - 5`. The expanded width is
`(12*n - phase + 3)//10`. The integer output start centers the added width
around the upright ink bounds and clamps to the 24-pixel canvas. IMG04 nearest
affine uses horizontal inverse coordinate
`left + 3 + 5*(x - start)/6 + phase/12` and keeps vertical positions.

Distinct upright placements can clamp to the same output start. Deriving the
sampling phase from the upright origin preserves the known separate placements
that the fixed-phase draft collapsed. The odd phase avoids half-pixel ties and
samples all source ink columns. If the expanded width cannot fit or cannot
grow, the style raises `ValueError("wide-style-cannot-fit")`.

The four-character style ID has a 62-character item ID. Its source payload
adds `WIDE` as the style marker and appends six one-byte values after the
geometry: scale numerator and denominator, source left ink column, output
start column, expanded width, and phase as signed two's complement. Earlier
upright, slant, and narrow style IDs and bytes remain unchanged.

Geometry family 06 adds a separate TRAIN source table with ten original
integer centerlines. It includes an asymmetric closed zero, an open two-stroke
four, and a crossed seven. The five existing style shards apply to that
geometry with the same seeds, shifts, width, PNG caps, and regeneration rules.
Families 00–05 and their generated bytes remain stable.

Geometry family 07 adds ten original TRAIN polylines with a notched closed
zero, an uncrossed seven with a bent descender, and a two-loop eight. Source
coordinates leave horizontal and vertical room for the existing shifts,
stroke widths and slants. Family 07 uses the existing five styles, seed
derivation, byte caps and regeneration rules. Verify distinct centerlines
against existing TRAIN designs and distinct decoded images across all 500 new
rows and the 3,500 retained rows. Prior PNG bytes and canonical source digests
remain unchanged. The 14/3/3 whole-family allocation stays fixed.

Geometry family 08 adds ten original TRAIN integer centerlines with distinct topology and anchors. It uses the five existing style transforms without changing prior family geometry, seeds, or generated bytes. The whole-family split remains 14/3/3. Before implementation, tests will require registration, uniqueness, bounded coordinates, and stable existing family fingerprints.


Geometry family 08 adds ten original TRAIN centerlines, registered with a distinct geometry fingerprint and literal anchors. It inherits the existing five style transforms, fixed split allocation and bounded regeneration. Families 09–19 were reserved at that checkpoint. Existing family and renderer outputs are unchanged.

Family 09 registry validation counts all ten authored families; previous family fingerprints remain pinned, and family 10 was then the first reserved TRAIN ID. The frozen-parent public RED for family 08 is retained as historical evidence; this later correction also updates inherited family-count assertions.

Family 08 corrective validation: every authored TRAIN design is required to be
unique across the complete authored set, not only within its own family. The
suite also pins registry count updates so adding a family cannot silently leave
an earlier family-count assertion stale.


Geometry family 09 adds ten original TRAIN integer centerlines and joins the
authored registry before rendering. Tests require ten complete in-range designs
and no exact centerline duplicate across the one hundred authored digits. It
uses the existing five styles and does not change any prior family geometry,
renderer, seed, item ID, or generated bytes. Families 10–19 were reserved at
that checkpoint. The whole-family 14/3/3 allocation stays fixed.

## TRAIN family 10 geometry

Family 10 supplies original integer centerlines for all ten digit labels
in its preassigned TRAIN slot. The source tables retain the geometry,
registry positions and split ownership of every earlier family. Family 10
uses the five existing rendering styles and their current seed, padding,
byte and regeneration rules. Its 500 rendered samples must have unique
decoded pixels across the increment and the retained TRAIN preview.
Check the ten authored designs independently against preceding TRAIN
families for exact and ordered affine equivalence. Families 11–19 were
reserved at that checkpoint. The 14/3/3 split stays fixed.

## TRAIN family 11 geometry

Family 11 adds an original ten-label integer centerline table in its assigned
TRAIN slot. It inherits the five existing styles, deterministic seed and item
identity rules, and PNG bounds. Verify all 500 decoded variants against the
retained TRAIN preview and compare each new source design against preceding
authored geometry for exact and ordered affine equivalence. Families 12–19
were reserved after that increment. Keep earlier geometry, split ownership,
and the smoke API stable.

## TRAIN family 12 geometry

Add ten original integer centerlines in the existing TRAIN family 12 slot,
using rounded shoulders, compact joins and a three-stroke flag-and-foot 1.
Pass each design through the five existing styles and ten seeded variants.
The 500 new decoded rasters must be distinct from one another and the existing
6,000 TRAIN rasters. Keep earlier source and PNG identities, the smoke API,
and the 14/3/3 split stable. Check each new design against previous designs
for exact and ordered affine equivalence. Families 13–19 were reserved
after that increment.

## TRAIN family 13 geometry

Author ten integer centerline designs in the final assigned TRAIN family,
using angular contours, a split 3 and a continuous crossing stroke for 8.
Render five existing styles across ten variants per label. Verify that
all 500 new decoded rasters differ from one another and the prior 6,500.
Compare the ten new designs against earlier geometry and one another for
ordered affine equivalence. Earlier images, source payloads and smoke
records keep their identities. The 14/3/3 assignment stays fixed. The
remaining six family slots were reserved at the end of that increment.

## Bounded DEVELOPMENT style-shard API

`iter_development_style_shard(family_id, style_id)` lazily emits 100
label-major records for one authored development family and one of the
existing five styles. `regenerate_development_shard_record(item_id)` takes
the same canonical ID format as the TRAIN path and regenerates one record.
Each record reports its development split. Derive membership from the fixed
family registry and reject any other role before loading geometry or rendering.
Malformed arguments use the existing type, length and canonical-ID guards.
The TRAIN entry points remain restricted to TRAIN, with existing bytes and IDs.

The first production development family, 14, adds ten original integer
centerlines. Its 500 opaque 24×24 rasters must be unique across styles and
disjoint from the 7,000 retained TRAIN rasters. Check source distinctness and
bind this increment separately from the earlier rotation and perspective
experimental fixtures assigned to development slots 14–16. Those fixtures
already exposed those development roles. This production increment does not
establish a fresh blind assessment. Families 15–19 were reserved when this
first development family was added.

## Development family 15 geometry

Author ten original digit centerlines in the assigned development family 15,
using tapered diagonals, stepped ends and a short diagonal crossbar in 7.
Render 500 opaque 24×24 images across the five existing styles. Compare the
new geometry and pixels with prior production and acquisition specimens.
Preserve all 7,000 TRAIN and 500 development family 14 PNG and source digests.
The earlier acquisition experiment already exposed development roles 14–16.
Keep those fixture identities separate from the new production specimens.
Families 16–19 stay reserved and no test observations are accessed.

## Development family 16 geometry

Author ten original centerlines in the final assigned development family,
with angular bowls, low joins and a single uncrossed 7. The existing
development entry points render 500 opaque 24×24 rasters across five styles.
Check exact source distinctness and decoded pixels against the 8,000 prior
production records, and compare separately with the historical acquisition
fixtures. Keep the 14/3/3 registry fixed and all earlier image and source
identities stable. The development roles were previously exposed through
separately versioned acquisition fixtures. Test families 17–19 remain
reserved and no test observations are accessed.
