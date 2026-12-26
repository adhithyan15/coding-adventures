# IC19: Toy Gallery, a dogfood app for the image codecs and render path

**Status:** accepted for P0. P1 to P3 are planned work.
**Parents:** `CLAUDE.md` rules 16-20; IC00, IC04, IC07, IC17, IC18; BR01;
B06 (zero dependency); BR10 (fault-injection and CWE standard, still a draft and
not yet in `code/specs/`; this spec cites its sections by number).
**Language:** Rust only.

## 0. Purpose

Find hidden bugs in Venture's image codecs and rendering path by using them the
way a real app would, at volume, with oracles that do not share our
assumptions. JPEG 4:2:0 and restart-marker decoding were broken for a long time
and the GIF encoder and decoder shared an off-by-one that every round trip hid
(#23224, #23126, #23225, #23226). The common cause: no test compared our pixels
with pixels produced by somebody else.

Success means: (1) a wrong pixel anywhere in the supported surface fails a
test; (2) every unsupported feature is listed, not discovered by users;
(3) the harness demonstrably goes red on the old decoders.

Non-goals: a photo product, networking, accounts, a UI in P0/P1, performance
benchmarking, replacing each package's own unit and CWE tests.

## 1. Inventory (origin/main, 2026-12-26)

### 1.1 Codecs and pixel crates (`code/packages/rust/`)

| Crate | Entry points | Limits that matter here |
|---|---|---|
| `pixel-container` | `PixelContainer {width,height,data}` RGBA8; `trait ImageCodec {mime_type, encode, decode}` | errors are `String` |
| `image-codec-jpeg` | `encode_jpeg`, `decode_jpeg`, `JpegCodec::new(q)` | encoder 4:4:4 only; decoder ignores sampling factors and restart intervals |
| `image-codec-gif` | `encode_gif`, `decode_gif` | single frame; an animated file is an error |
| `png` (+ `paint-codec-png`) | `decode_png_rgba`, `decode_png`, `encode_png`, `encode_png_rgba` | decodes only 8-bit RGB/RGBA, non-interlaced; no grey, palette, 16-bit, Adam7. There is no `image-codec-png` crate |
| `image-codec-{bmp,ppm,qoi}` | `encode_*`, `decode_*` | |
| `image-codec-webp` | `encode_webp(q)`, `encode_webp_lossless`, `decode_webp` | |
| `image-codec-{jxl,tiff,ico,dng}` | `encode_*`, `decode_*` | ICO uses `png` |
| `image-codec-{cr2,nef,arw,raf,orf,rw2}` | camera RAW decoders | out of scope until P2 |
| `image-geometric-transforms` | `flip_*`, `rotate_90_cw/ccw`, `rotate_180`, `crop`, `pad`, `scale`, `rotate`, `affine`, `perspective_warp` | |
| `image-point-ops` | invert, threshold, posterize, brightness, contrast, gamma, greyscale, sepia, saturate, hue_rotate, colour matrix, LUTs | |

**Hardened decoders.** The JPEG hardening (PR #23315: typed `JpegError`,
`DecodeLimits`, `decode_jpeg_detailed` with damage warnings, sampling and
restart support) and the GIF fix (PR #23304: `try_decode_gif_with_limits`,
typed errors, a canvas-sized result) replace the decoders P0 was written
against, which the table above describes. The adapters use those entry points.
The JPEG adapter reports either warning (`truncated`, `corrupt`) as damage; the
GIF decoder has no damage report, it decodes or refuses. Both adapters pass the
gallery's own pixel limit to the decoder, so a sweep that admits large
photographs is not refused by the decoder's smaller default; they hold that
limit to 64 million pixels (2^26) whatever a caller asks for. `ingest` refuses
a damaged file outright: there is no posting it with a warning, as a browser
would show it.

**No EXIF orientation anywhere.** The JPEG README says so. Tracked as #23339.

### 1.2 `code/programs/rust/image-convert`
A CLI that detects a format, decodes to `PixelContainer` and re-encodes (all
crates above). It is a single binary with `run(args) -> i32`, no library seam
and no `required_capabilities.json`. The gallery must not grow a second copy of
its format dispatch: extract it to `image-format-registry` (P1) and make
`image-convert` consume it.

### 1.3 Headless render path
No UI is needed.

1. `venture-browser-core`: `BrowserPagePipeline { theme, viewport, measurer,
   shaper, metrics, resolver }` loads a URL through an injected
   `BrowserResourceFetcher` (a closure works), then emits subresource requests.
2. `html-to-layout` and `html-to-paint` produce a `PaintScene`. Images are
   resolved by `resolve_scene_image_resources*` or `decode_image_resource`.
3. `paint-vm-cairo::render(&PaintScene) -> PixelContainer` (native Cairo on
   Linux/BSD; a smoke renderer elsewhere, so pixel oracles run on Linux only).
4. `paint-codec-png::encode_png` writes the result.
   `venture-browser-visual-fixtures` already does this end to end with a
   `DeterministicFont`; reuse its wiring.

**Finding, filed as its own issue:** `html-to-paint` decodes only GIF and JPEG
(`SupportedImageFormat`). An `<img>` pointing at a PNG renders as broken. It is
fixed in P1.

### 1.4 Mosaic
Mosaic is the right later host. `photo-picker-mosaic-app` shows `files.open`
(UI59), but it reports name, type and size only, and UI88 (images from app
data) is proposed, not implemented. So a Mosaic UI is P3 and depends on both.

## 2. What the app does

Headless: a library (`toy-gallery`) and a CLI. A "gallery" is a store of posts
(original bytes, decoded metadata, derived images, caption). Every flow is a
sequence of library calls that the harness can also drive directly.

| # | Flow | Exercises | Checked by |
|---|---|---|---|
| F1 | **upload** bytes with an untrusted name and caption | sniffing; decode of every format and mode; `DecodeLimits` | O-a, O-d, O-c |
| F2 | **thumbnail** (fit 64, 320, 1080), **crop**, **rotate**, **flip** | `scale`, `crop`, `rotate_*`, `flip_*` | O-b |
| F3 | **auto-orient** from EXIF tag 1-8 (P1, needs a small `exif-orientation` reader) | orientation | O-a, O-b |
| F4 | **filters**: every `image-point-ops` function at edge and typical parameters | pixel ops | O-b, O-d |
| F5 | **export** to every format; JPEG and WebP at q 1, 25, 50, 75, 90, 100 | encoders | O-a (an independent decoder reads our file), O-b |
| F6 | **animated GIF**: import frames, delays, disposal; export | multi-frame | P0/P1: a typed "unsupported" is recorded. P2: full oracle once the codec grows frames |
| F7 | **feed**: an HTML+CSS page with many `<img>`, sized, scaled, clipped, rounded, broken and pending; render to PNG | parser, layout, paint, Cairo | O-b (img equals decode), O-d |
| F8 | **hostile upload**: truncated, bit-flipped, trailing junk, wrong extension, 65535x65535 header, decompression bomb | refusal paths | O-c |
| F9 | **reopen**: load the store again, re-derive, compare hashes | determinism | O-c |

### 2.1 Verdicts
Every case ends in exactly one of:

| Verdict | Meaning | Fails the run? |
|---|---|---|
| `match` | pixels agree with the oracle | no |
| `unsupported(feature)` | typed refusal of a feature in the checked-in support matrix | no |
| `rejected` | typed refusal of damaged or over-limit input, and the reference also rejects or flags it | no |
| `mismatch` | we returned `Ok` with wrong size or pixels | yes |
| `false-refusal` | the reference decodes it, we refuse, and the matrix says we support it | yes |
| `false-accept` | we return clean `Ok` where the reference reports damage | yes |
| `crash` / `over-budget` | panic, abort, stack overflow, timeout, heap bound exceeded | yes |

The **support matrix** (`support.json`: format x mode x supported) is what stops
"unsupported" from hiding bugs. A row may move from unsupported to supported,
never back without review. An `unsupported` verdict for a mode marked supported
is a `false-refusal`.

A supported case is a valid file, so a reference that calls it damaged is
broken or merely warning. Such a case is `inconclusive`, which fails the run,
whatever our decoder did: otherwise a reference that always fails would turn
every refusal of ours into `rejected`. "Reference reports damage" can pass only
for a case the manifest does not mark supported, or for a file of unknown
validity (below).

**Files of unknown validity.** A manifest case is known to be valid or not by
whoever wrote it. A file the sweep fetched is not: its headers were read and
nothing more, so "supported" is only a guess about its mode. The sweep marks
such cases `Validity::Unknown`, and then:

| Reference | We refuse | We return `Ok`, flag damage | We return `Ok`, clean |
|---|---|---|---|
| refuses or reports damage, no picture | `rejected` | `rejected` | `false-accept` |
| reports damage, gives a whole picture | `rejected` | `rejected` if pixels agree, else `mismatch` | `false-accept` if pixels agree, else `mismatch` |

A `false-accept` here is reported as "silent accept of damaged input". The only
reference that gives a whole picture with damage is `djpeg` exit 2 whose output
parses at the stated size. "We flag damage" is whatever the codec's API can
say: the JPEG adapter passes `decode_jpeg_detailed`'s warnings through. Example
(ianare `corrupted.jpg`): `djpeg` warns "premature end of data segment" and
writes a whole picture. The decoder flags the file and is within tolerance,
which is `rejected`. The same decoder behind an adapter that drops the flag is
a `false-accept`.

## 3. Oracles

### 3a. Differential testing

**Dependency policy.** By owner direction the dependency gate blocks only
dependencies that ship to customers. Test-only and reference (oracle) crates such
as `image`, `zune-jpeg`, `gif` and `png` are allowed. The checker that enforces
this, `code/scripts/third_party_dependency_policy.py`, still reads
`dev-dependencies` against
`code/specs/data/third-party-dependencies/rust-allowlist.json` today; a separate
change updates it. Until that lands, IC19 adds **no** crates.io dependency and no
allowlist entry. After it lands, P1 adds in-process oracle adapter crates over
`image`, `zune-jpeg`, `gif` and `png`. Each is marked test-only and is never a
normal dependency of anything that ships. They implement the same
`ReferenceDecoder` trait as the committed and process oracles, so the trait does
not change. (The repo's own `png` crate is a different, path crate; an adapter
must rename the crates.io one.)

**Permitted routes, in order of use:**

1. **Committed reference fixtures.** Files written by an independent encoder,
   with the pixels an independent decoder read from them, generated once and
   checked in with tool versions and commands (the practice the JPEG hardening
   change, PR #23315, also follows). No build dependency. PR lane.
2. **Out-of-process oracles** in the nightly job: system programs, run as
   child processes, never linked. `djpeg`, `cjpeg`, `jpegtran`
   (`libjpeg-turbo-progs`); `giftext` (`giflib-tools`);
   `giftopnm`, `pngtopnm`, `tifftopnm`, `bmptopnm` (`netpbm`); `dwebp`, `cwebp` (`webp`).
   The dependency script inventories package-manager ecosystems, not apt
   tools, so CI would accept this; B06 still counts tools as dependencies, so
   the apt list in nightly CI is pending the owner (section 8). Pin versions
   and record them in every report.
3. **Pillow** is already in the Python allowlist, but using it means Python
   oracle scripts in a Rust-only product. Use it only as a second opinion when
   producing fixtures by hand, not in the harness.

A required tool that is missing is a **failure** of that lane, never a skip
(CI-S15).

**Which program may judge a GIF.** Not `gif2rgb`: it composites every frame,
writes the palette colour where a pixel is transparent and applies the last
image's colour table to the whole screen, so real files give false mismatches
(found while building the nightly corpus). The process oracle runs
`giftext` for the screen size and the first image's position,
`giftopnm -image=1` for its colours, and `giftopnm -image=1 -alphaout=-` for
its transparency mask. The reference is the logical screen, transparent black,
with the first image placed on it. `image-codec-gif` returns the same canvas.

`djpeg` exit 1 (gave up) and exit 2 (decoded with warnings) both mean "the
reference says damaged", never `inconclusive`. A whole picture written with
exit 2 is kept for files of unknown validity (section 2.1). A file `djpeg -rgb` cannot
convert at all (CMYK, for example) therefore counts as damaged too.

The same statuses also come from a tool that cannot run properly at all (a
wrong program, an unknown flag). So before "damaged" is believed, the same
program with the same arguments must read a small known-good file that the
oracle carries. If that control run fails, the answer is "unavailable" and the
case is `inconclusive`.

A reference that exits 0 but writes anything to standard error is also
`inconclusive`: its pixels may be a guess. Excusing a warning needs its exact
text and a citation; one is excused (section 4.3).

**Comparison rules** (in `image-oracle`, one table, reviewed):

| Case | Rule |
|---|---|
| dimensions | exact |
| BMP, PPM, QOI, PNG, TIFF, lossless WebP, GIF first frame | exact RGBA (composited as the format defines; PPM ignores alpha) |
| JPEG decode vs `djpeg` default (integer IDCT, fancy upsampling) | max channel difference 3 and mean below 0.6 (the values the JPEG hardening reference tests use) |
| lossy encode, read by the reference | our decode vs reference decode within the JPEG rule; reference vs source PSNR at or above a per-quality floor |
| damaged input | same accept/reject class as the reference, else a documented row in a divergence list |

A tolerance is never widened to make a failure pass; that needs a spec change.
Two metrics (max and mean) are required because nearest-neighbour chroma or a
shifted MCU row passes a mean-only check on smooth images.

Where two references disagree, record both and follow browser behaviour
(Chromium's libraries), as the JPEG and GIF specs already do.

**Exact-answer cases** need no tool: DC-only JPEG blocks and hand-assembled GIF
and PNG files whose pixels follow in closed form from the standard. They check
the reference pipeline too.

### 3b. Metamorphic relations
`d` = decode, `e` = encode. All run in the PR lane; no external tool.

| Id | Relation |
|---|---|
| M1 | lossless formats: `d(e(x)) == x` (GIF: when x has at most 256 colours and alpha is 0 or 255) |
| M2 | lossy: `d(e(x,q))` within the format's floor for q; error does not grow materially as q rises |
| M3 | re-encode: for lossless, `e(d(e(x))) == e(x)`; for lossy, ten generations stay above a floor (drift detector) |
| M4 | transcode chain `x -> A -> B -> C` over lossless formats returns x exactly |
| M5 | crop: `d(e(crop(d(f))))  == crop(d(f))` for lossless e. Nightly: `d(jpegtran -crop f) == crop(d(f))` on MCU-aligned rectangles, comparing the interior (edge upsampling legitimately differs) |
| M6 | geometry: four quarter turns, two flips and `scale` to the same size (nearest and bilinear) are identities; flips commute as expected; full crop is identity |
| M7 | prefix: for every prefix p of f, `d(p)` is an error, or a result flagged damaged whose complete rows agree with `d(f)`. Never a clean `Ok` different from `d(f)` |
| M8 | suffix: appended junk after the end marker changes nothing, or is flagged |
| M9 | restart: the same source encoded by `cjpeg` with and without `-restart` decodes identically |
| M10 | sampling: a flat-colour image decodes to the same colour under every sampling mode |
| M11 | `<img>` at 1:1 on an opaque background: the pixels inside the image rectangle of the rendered page equal `d(f)` composited (exact for opaque; +-1 with alpha) |
| M12 | an `<img>` inside a clipping box equals the same crop of M11; scrolling shifts, never changes, image pixels |

M1 and M2 alone are weak (encoder and decoder share bugs; see the lesson "An
encoder and decoder written together can share a bug that every round trip
hides"). They never count as evidence that a decoder is correct.

### 3c. Invariants
- No panic, abort or stack overflow on any input. In-process runs use
  `catch_unwind` to keep going; nightly runs each case in a child process so
  aborts are caught.
- Bounded memory: peak heap within a stated function of `DecodeLimits`,
  measured by a counting allocator in a single-test binary (BR10 4.3).
- Bounded time: deterministic work proxies where a codec exposes them; a
  process watchdog in nightly. No wall-clock assertion inside a test.
- Determinism: same bytes give same pixels and same verdict across two runs,
  across a store that returns short reads of seeded sizes, and regardless of
  which files were decoded before (decode order shuffled by seed).
- No silent damage: a truncated or corrupted input is never a clean success.

### 3d. Golden pixel hashes
`golden.tsv`: `case-id, sha256(input), width, height, sha256(rgba), provenance`
for the curated corpus and the feed renders (repo `sha256` crate). A hash
change fails the build; updating it needs `--bless` plus a shard explaining
why. A golden is blessed only after the case has passed O-a. Goldens detect
change, not correctness.

### 3e. Testing the oracles
Each oracle has a negative control: a deliberately wrong decoder passed in
through the codec trait (nearest-neighbour 4:2:0; ignores restart markers;
drops the last row; returns clean `Ok` on a prefix; off-by-one LZW width).
The harness must report each. No patching: these are test implementations.

## 4. Corpus

### 4.1 Real images
**Primary: Zenodo record 24390823**, DOI 10.5281/zenodo.24390823, "Cauliflower
Image Dataset", **CC BY 4.0** (from the record's licence field). 701 smartphone
photographs in five zips of 19-25 MB (about 111 MB) plus a small metadata zip,
each with a published MD5. Verified from this sandbox: part 3 downloaded, MD5
matched, 111 baseline JPEGs, all 4:2:0, mostly 590x1280.

Limits: it was resized to 1280 px and EXIF-stripped, so it gives real 4:2:0
content but no orientation, progressive or unusual-encoder variety. Restart
markers were not checked and must not be assumed. Labels are irrelevant to us.
Attribution goes in `corpus/ATTRIBUTION.md`.

**Variety (P1/P2):**
- `nyuuzyou/OpenGameArt-CC0` on huggingface.co (dataset card: **CC0-1.0**,
  revision `9c26738cbece58950c8208debb0d3f257fa7c975`): real third-party PNG,
  GIF, JPEG, BMP from many tools inside ~0.5 GB zips. Verified: HTTP range
  requests work; the tail of `2D_Art_00.zip` listed 311 PNG, 20 JPG, 7 GIF,
  1 BMP and 134 nested zips. Fetch selected members by range into a pinned
  manifest. Anonymous requests are rate limited (hit during research), so this
  source is never required in a PR lane.
- A camera set with original EXIF for orientation (candidate seen:
  Zenodo 24279191, CC BY 4.0, "original JPEG images ... original EXIF", but
  7-11 GB per zip; needs member-level ranged fetch, not yet verified).

Rejected: sets with unclear or research-only terms (Flickr-derived, DIV2K,
Kodak), and URL-only metadata sets whose image hosts are not reachable.

### 4.2 Synthetic generation
`gallery-corpus` enumerates **specifications** of cases in Rust; the bytes come
from independent encoders (committed for PR, produced live in nightly), plus a
Rust hand-assembler for structures tools will not emit. Our own encoders are a
third source, used for F5 only.

| Format | Axes |
|---|---|
| JPEG | sampling 4:4:4, 4:2:2, 4:4:0, 4:2:0, 4:1:1, grey, RGB; quality 1, 50, 90, 100; restart none, 1 MCU, 1 row, 5 rows; optimized Huffman; sizes 1, 7, 8, 9, 15, 16, 17 per side and 33x29; progressive, arithmetic, CMYK, 12-bit as expected refusals |
| GIF | palette 2..256; LZW code-width boundaries, table full, early and late clear; interlace; global and local tables; transparency; frame offset and partial canvas; disposal 0-3 x transparency (P2); 87a and 89a |
| PNG | colour types 0, 2, 3, 4, 6 x legal bit depths x Adam7 off/on; all five filters; split IDAT; tRNS; bad CRC and Adler |
| BMP, QOI, PPM, TIFF, WebP, ICO | each variant the codec's spec claims, plus the nearest unclaimed one |

Content generators: flat, ramps, one-pixel checkerboard, high-frequency chroma
(the formula in the JPEG fixtures), seeded noise, and alpha patterns. Smooth
content alone hides upsampling errors. Full cross products run nightly; the PR
lane takes a seeded pairwise sample plus the committed set.

### 4.3 What lives where

| Tier | Contents | Budget |
|---|---|---|
| checked in | small fixtures, reference pixels, goldens, manifests, provenance | 2 MB total, 64 KB per file |
| PR lane | checked-in only; **no network, no external tool** | |
| nightly fetch | pinned URL + size + SHA-256 per file (MD5 also checked where published), cached | 1 GB cache, ~150 MB for P0/P1 |

Downloading is a CI step (`curl`, and `git` for one repository), not a library.
Every file is listed in `toy-gallery/corpus/corpora.tsv` with its URL, size,
SHA-256 (and MD5 where the publisher gives one) and licence; a mismatch or an
unlisted file fails the run. Downloads are untrusted input. Zips, and byte
ranges of large zips, are read by `gallery-corpus` with name, count and size
limits.

**The nightly corpus** is about 240 MB, above the 150 MB first estimated and
within the 1 GB cache:

| Corpus | What it adds | Licence | Use |
|---|---|---|---|
| Zenodo 24390823, cauliflower | ~700 baseline 4:2:0 photographs | CC BY 4.0 | checked, derived from |
| Zenodo 25042713, bioformats EXIF | large camera files, EXIF | CC BY 4.0 | checked |
| libpng 1.6.43 (PngSuite, testpngs) | every PNG type and depth | PngSuite, libpng | checked; 60 files committed |
| libjpeg-turbo 2.1.5 testimages | arithmetic, 12-bit | IJG | checked; 4 files committed |
| OpenGameArt CC0, two byte ranges | GIFs and PNGs from many tools | CC0 1.0 | checked; 5 GIFs committed |
| giflib 5.2.2 pictures | GIF structures | MIT and mixed | **fetch only** |
| Pillow 13.0.0 test images | odd and damaged files of all three | MIT-CMU and mixed | **fetch only** |
| ianare/exif-samples, pinned commit | camera EXIF, orientations | CC BY-SA 4.0 and mixed | **fetch only** |

**Fetch-only corpora** are decode input in the nightly lane and nothing else.
They are never committed, never redistributed (report artifacts carry no input,
output or difference image derived from them) and never minimised into a
fixture. A reproducer found in one is re-created as a synthetic file, or
derived from a CC0 or CC BY source, before it is committed. This also limits
steps 1, 2 and 5 of section 6 for these corpora: a finding records corpus, file
name, digest, verdict and metrics.

**Derived variants.** The photographs hold one structure, so `derive.sh` uses
the pinned libjpeg-turbo tools to write progressive, restart-marker,
arithmetic, greyscale, 4:4:4, 4:2:2, 4:4:0, 4:1:1, low-quality, RGB and
EXIF-orientation versions of a few of them. Restart versions are listed with a
restart-free twin (relation M9).

**CI-only deviation: system tools.** The repository has no tar or gzip reader.
The nightly workflow unpacks source tarballs with system `tar`, only after
their SHA-256 is verified, only named members, and refuses links and special
files. `derive.sh` likewise uses `unzip` for the photographs it rewrites.
Nothing outside CI does this.

**The sweep.** `toy-gallery sweep --corpus DIR --list FILE` checks fetched
files, which have no manifest and no reference pixels. Each file's size and
support is read from its headers, the external decoders are the only reference,
and the checks are those of section 3 (pixels, determinism, prefixes capped by
a byte budget so large photographs stay affordable, restart twins). Every file
is named in the output before it is decoded. The run reports how many files
held each structure and fails if a structure listed in
`required-structures.txt` occurred in none, or if it checked no file. Its
summary also counts the checks that ended `rejected`: they pass, so without a
count a decoder that began refusing or flagging sound files of unknown validity
would look like nothing had changed.

An archive member too large to inflate has only its name to go by. It fails the
run when the name ends in `.jpg`, `.jpeg`, `.jpe`, `.jfif`, `.gif` or `.png`
(any case) and is counted as ignored otherwise. A picture under another name is
missed by this one check.

| Format | A refusal is a bug when the file is |
|---|---|
| JPEG | sequential Huffman, 8 bit, 1 or 3 components, one scan |
| GIF | a single image |
| PNG | 8 bit, RGB or RGBA, not interlaced |

**Named reference workaround: `giftext-empty-comment`.** A GIF comment
extension with no data sub-blocks (`21 FE 00`) is valid, and netpbm, Wuffs
(Chromium's GIF decoder) and our decoders read past it. `giftext` 5.2.2 calls
`DGifGetExtensionNext` even when `DGifGetExtension` has already consumed the
terminator, loses its place and reports the file as damaged. So `giftext` alone
is given the file without such extensions. A comment never changes the picture,
the other two tools and our decoder still get the original bytes, and the pixels
are still compared, so the workaround excuses nothing of ours. Sources:
`giflib-5.2.2/giftext.c` (`EXTENSION_RECORD_TYPE`) and `dgif_lib.c`;
`wuffs/std/gif/decode_gif.wuffs` (`skip_blocks` ends at a zero size byte);
Skia `src/codec/SkWuffsCodec.cpp`, which Blink's `gif_image_decoder.cc` calls.

PNG comparison is exact. Its reference is netpbm's `pngtopam -alphapam`, with
sixteen-bit and low-depth samples scaled to eight bits, rounding to nearest.

## 5. Packaging

Paths: libraries in `code/packages/rust/`, the binary in
`code/programs/rust/toy-gallery/`. Every crate: `BUILD`, README,
`CHANGELOG.d/`, truthful `required_capabilities.json`,
`code/specs/<pkg>.warrant`, `code/specs/<pkg>.hardening.json`,
`#![forbid(unsafe_code)]`, BR10 lint sets, 95% line and branch coverage.

| Crate | Responsibility and injected interfaces | Capabilities | CWE classes beyond BR10 3.0 (exploit test sketch) |
|---|---|---|---|
| `image-oracle` | comparison metrics, verdicts, tolerance table, `trait CodecUnderTest`, `trait ReferenceDecoder`, committed-reference implementation over `gallery-corpus`'s `ByteStore`, bounded PNM parsing, relations M7 and M9, the known-mismatch list | none | 20, 130, 682 (mismatched sizes, NaN PSNR, short reference buffer) |
| `gallery-corpus` | `trait ByteStore`, manifest parsing, case enumeration, source images, GIF hand-assembler; verified archive reading (P0b) | none | 22 (zip-slip names), 409 (zip bomb), 354 (wrong digest refused), 130 |
| `image-oracle-process` | `ReferenceDecoder` over `trait ProcessRunner` (program id from a fixed enum, argv array, stdin bytes, output cap, deadline) | none in the library; the runner adapter lives in the CLI | 78/88 (file name `-outfile x`), 789 (PNM header claims 65535^2), 400, 130 |
| `image-relations` (P1) | M1-M12 and 3c as functions over the traits | none | 190, 682 |
| `image-format-registry` (P1) | sniff, decode, encode dispatch extracted from `image-convert`; typed `Refusal` | none | 436 (extension vs content), 843, 789 |
| `exif-orientation` (P1) | bounded reader of the orientation tag | none | 129, 130, 835 (IFD loop), 789 |
| `toy-gallery` (program, `code/programs/rust/toy-gallery`) | a library part with the app flows (F1 to F9; `trait GalleryStore`, `Clock`, codec adapters, limits; `PageRenderer` from P1) and a binary part, the composition root: filesystem store, system clock, process runner (Cairo renderer from P1); commands `ingest`, `check`, later `feed`, `run-case`, `report` | the library takes everything by parameter; the program declares `fs`, `proc` and `time` (`ffi` cairo from P1) | 22/23/59 (upload name `../../x`), 79/116 (caption in feed HTML, P1), 367, 426 (absolute tool paths), 209/532, 789, 770 (post and pixel totals), 1284 |

Notes:
- Collaborator faults (BR10 4): `ByteStore`/`GalleryStore` errors, short
  reads, disk full, corruption on read; `ProcessRunner` spawn failure,
  non-zero exit, truncated and over-long output, timeout; renderer refusal;
  clock jumps. A reference failure is `inconclusive`, which fails the run; it
  is never read as agreement.
- Store keys are generated by the library (digest of content); upload names are
  data only, never paths.
- Seeds and limits are arguments, never environment variables.
- The only clock use is post timestamps and feed order.

**Named reference workaround: `png-sbit`.** `sBIT` only records how many bits
of a sample were once meaningful; it does not change the stored samples.
netpbm 11.05 `pngtopam` rescales to that depth and, when the channels differ,
warns on standard error (PngSuite `basn3p02` and `basn3p04`), and a tool that
warns is not believed. So `pngtopam` alone is given the file without `sBIT`.
What we compare against is what a browser shows, and browsers and libpng's
default read path do not rescale by `sBIT`: libpng rescales only if the caller
asks with `png_set_shift` (libpng manual), and Chromium's PNG decoder
([`png_image_decoder.cc`, 130.0.6723.58](https://github.com/chromium/chromium/blob/130.0.6723.58/third_party/blink/renderer/platform/image-decoders/png/png_image_decoder.cc))
neither reads `sBIT` nor calls it. An `sBIT` chunk with a wrong CRC is left in
place: that is damage, and the reference must see it.

**Named excused warning: `iCCP: known incorrect sRGB profile`.** libpng
recognises a few old sRGB profiles with bad header data and warns
([libpng 1.6.43 `png.c`](https://raw.githubusercontent.com/pnggroup/libpng/v1.6.43/png.c),
`png_compare_ICC_profile_with_sRGB`). The profile is colour metadata that is
not applied to the samples, so `pngtopam`'s output does not depend on it. The
chunk is left in the file. The warning is excused for `pngtopam` only, and only
when its standard error is exactly the line
`libpng warning: iCCP: known incorrect sRGB profile`; anything more, less or
different leaves the case inconclusive. libpng 1.6.47 no longer contains the
message, so an upgrade can only stop the excuse from matching.

### 5.1 Two modes

| | PR (fast) | Nightly (deep) |
|---|---|---|
| Time budget | under 60 s of test time | under 2 h |
| Seeds | 0..32 | random, printed; failing seeds are added to a fixed list |
| Corpus | checked in | checked in + fetched + live generated |
| Oracles | committed references, exact-answer, M-relations, invariants, goldens | all, plus external tools and `jpegtran` |
| Isolation | in process | child process per case, watchdog, memory limit |
| Scope | crates affected by the diff, codecs included | everything |
| Faults | enumerated at every call site | seeded multi-fault plans, mutation of real files |

The PR lane must be selected when any codec, pixel, `html-to-paint` or
`paint-vm-cairo` crate changes, not only when the gallery changes. Dependency
edges give this if the app depends on them; test it in the build plan.

## 6. Reporting a discrepancy

1. The run writes `findings/<signature>/`: `case.json` (ids, verdict, seed,
   commit, tool versions, metrics, first differing pixel), input, our output,
   reference output, a diff image, and `issue.md`. The run exits non-zero.
2. **Minimize.** Generated case: shrink the parameters (size, content, restart,
   sampling) while the same verdict holds. Real file: `jpegtran` crop or
   re-encode where the bug survives, otherwise bounded byte-level delta
   debugging that preserves the verdict kind. Step budget, deterministic.
3. **Signature** = format, mode, verdict, coarse metric class. It deduplicates.
4. A CI step (not the library) files or comments on a GitHub issue labelled
   `venture`, `image-codec`, `dogfood` using `issue.md`. It quotes no file
   contents or local paths.
5. The fix PR adds the reproducer (64 KB or less) to the owning codec's
   `tests/fixtures/` with provenance and attribution, failing first. The
   gallery keeps only the manifest reference, so there is one copy.
6. A confirmed, not-yet-fixed finding goes in a reviewed `known.json` with its
   issue number. It is still run and reported; an entry that stops reproducing
   fails the run until removed. No test is skipped.

## 7. Phasing

Sizes are rough non-test plus test Rust lines.

### P0: catch the bugs we already had (about 2-3k lines)
- `image-oracle`, `gallery-corpus` (JPEG and GIF enumeration only), and a
  `toy-gallery` CLI with `ingest` (upload, decode, thumbnail, export PNG) and
  `check`.
  P0 has one crate for the program: its `lib.rs` holds the flows behind
  injected interfaces and its `main.rs` binds real capabilities.
- Committed matrix from `cjpeg`/`djpeg`: sampling {4:4:4, 4:2:2, 4:4:0, 4:2:0,
  4:1:1, grey} x restart {none, 1 MCU, 1 row} x sizes {1x1, 9x7, 17x16, 33x29}
  (72 files, well under 1 MB with compressed references), and a GIF set from an
  independent encoder crossing LZW width boundaries.
- Relations M7 and M9; panic and limit invariants; the negative controls of 3e.
- `image-oracle-process` with `djpeg`, `giftext` and `giftopnm` only.
- Two GIF behaviour fixtures: a transparent colour, and two frames (listed as
  unsupported; the reference is the first frame).

### P0b: real photographs, nightly (after the owner's decisions, section 8)
- A nightly job over the five Cauliflower zips, with `djpeg`.

**Acceptance:** `check` against the pre-hardening JPEG decoder (today's
origin/main) reports mismatches on 4:2:0 and restart cases; against the
hardened decoder (PR #23315) it is clean; the old GIF LZW width bug is reported,
and the fix (PR #23304) is clean. Restart markers are caught by the committed
matrix, 4:2:0 by both.

**The known-mismatch list must only shrink.** P0 merges while the decoders on
main are still wrong, so the mismatches that exist then are listed in
`known.tsv`, one row per (case, check), each naming the PR that fixes it. A row
is `case, check, verdict, detail, link`. The detail pins how bad the failure
is: numbers such as `max=2 sum=12 samples=8` or `bad=4 max=255 sum=27` are
ceilings, any other text (a refusal message) must match exactly, and `-` means
there is none. A failure with another verdict, a larger number or another
message is not covered and fails the run. A run that tries every prefix also
fails on a number below its ceiling ("stale: tighten"), so ceilings cannot stay
loose. For `pixels` that rule applies only when the reference is the stored
one the ceiling was measured against: a live tool of another version may
disagree slightly less, which says nothing about our codec. A live tool that
disagrees *more* still fails. Prefix and restart numbers compare our codec with
itself, so they are always tightened. The committed corpus has had no rows since PRs #23315 and
#23304. The prefix check tries every prefix
and reports the worst verdict (`crash`, then `mismatch`, then `false-accept`),
so a known accepted prefix cannot hide a wrong one. The cases still run. A row whose mismatch no longer reproduces fails the run, so the
change that fixes a decoder must delete its rows in the same pull request
(whichever of the two merges second does it). Adding a row needs review and an
issue or PR link; a mismatch with no row fails the run.

### P1: the app and the render path (about 4-6k lines)
F2-F5, F7-F9; `image-format-registry` (and `image-convert` moved onto it);
`image-relations`; `exif-orientation`; feed rendering with M11/M12 and goldens;
PNG, BMP, QOI, PPM, WebP, TIFF oracles; PNG matrix; OpenGameArt sample;
in-process oracle adapters over `image`/`zune-jpeg`/`gif`/`png` once the
test-only dependency rule lands;
support matrix; minimizer and issue filing.
Expected early findings: PNG `<img>` not rendered, PNG modes unsupported,
animated GIF refused, EXIF ignored.

### P2: breadth (about 3-4k lines plus codec work it uncovers)
Animated GIF frames and disposal (needs a codec API change, spec IC07 first);
progressive JPEG if the codec gains it; JXL, ICO, DNG and RAW; long mutation
campaigns; a camera EXIF set.

### P3: Mosaic UI
After UI88 and a `files.open` that returns bytes.

### What P0 built differently

- M7 compares a prefix flagged as damaged with the full decode by dimensions
  only, not row by row. A panic on the full file is `crash`. Follow-up (P1):
  once a decoder reports how many rows of a damaged result are valid, compare
  those rows with the full decode.
- The support matrix in P0 is the `supported` column of the fixture manifest;
  `support.json`, goldens and the finding directories of section 6 are later
  work, and the reviewed list is `known.tsv`.
- `check` reads committed reference pixels unless a decoder path is given.
- The directory store checks a name, then the canonical parent, then opens.
  It does not open relative to a directory handle (the standard library has no
  safe way to), so another process that can already write the gallery
  directory could swap a parent in between. Outsiders cannot: names are
  restricted and links are refused. The open itself does not block on a pipe
  swapped in, and the opened file must be the one that was checked.
- A decoder program runs in its own process group, and a run that times out
  kills the group (Unix only). A child that called `setsid` is outside the
  group and survives; the run still fails as `inconclusive`.
- P0 exports PNG only and never re-reads its own export as evidence.
- A declared-size guard runs before any decoder, because the decoders on main
  allocate from the header.

## 8. Decisions

1. **Apt oracle tools in nightly CI** (`libjpeg-turbo-progs`, `giflib-tools`,
   `netpbm`, `webp`): approved by the owner. They run only as child processes,
   are never linked, and their versions are pinned in `apt-tools.lock` and
   recorded in every report.
2. **crates.io oracle crates:** decided by the owner: allowed as test-only
   dependencies once the dependency gate that blocks only shipping dependencies
   lands. The checker change is separate work. P0 and P0b add no such crate;
   in-process crate oracles come later.
3. **CC BY 4.0 data:** approved by the owner for nightly runs and as minimised,
   checked-in reproducers with attribution.
4. **PNG `<img>` support:** decided. It is filed now and fixed in P1.
5. **Corpus set:** the table in section 4.3 is adopted. Only PngSuite/libpng
   PNGs, four libjpeg-turbo files with their notices and five CC0 GIFs are
   committed; everything else is fetched nightly.
6. **Fetch-only corpora:** ianare/exif-samples, Pillow and giflib, under the
   rule in section 4.3.
7. **Tarballs:** unpacked in the workflow with system `tar` after checksum
   verification, a CI-only deviation. No Rust tar reader for now.
8. **raw.pixls.us:** not used; the network policy is not widened for it.

### What P0b built differently

- **Pins.** `apt-tools.lock` also pins `libpng16-16t64` and `zlib1g`, which
  decode for `pngtopam`; their versions are in every report with the tools'.
- **Fetch redirects.** `fetch.sh` follows redirects but checks where the bytes
  finally came from: the pinned URL itself, or Hugging Face's storage CDN
  (`us.aws.cdn.hf.co`, `cas-bridge.xethub.hf.co`). Size and digests are still
  checked.
- **Archives.** The compressed bytes read from one zip are limited to twice its
  length, so overlapping entries cannot multiply the work. A member over the
  16 MiB input limit is not inflated; if its name ends like a picture
  (`.jpg`, `.jpeg`, `.gif`, `.png`) it fails the run as a plain file would.
  Other names are only counted: the art archives may hold large project files,
  and without inflating a member its name is all there is to go by.

- One command, `sweep`, both checks the files and counts structures; there is
  no separate profiling step.
- The report holds names, digests, sizes and verdicts, never file content.
- **Not met:** cases are not isolated in child processes. A decoder that aborts
  or overflows its stack ends the run (it fails, and the last `file` line names
  the input), and the files after it are not checked until it is fixed.
- **Ceilings and live references.** `sweep`, the only live-tool run of the
  nightly, takes no known list, so it has no ceilings: every failure is a
  failure. It also never tightens one if a list is given by hand (it tries a
  capped number of prefixes). `check` with live tools follows section 7: larger
  numbers fail, smaller `pixels` numbers are accepted.
- There is no nightly known list. The nightly is expected to be red until
  pull requests #23315 (JPEG) and #23304 (GIF) land. By owner direction that is
  acceptable (nothing is deployed from main), so this lane does not wait for
  them.
