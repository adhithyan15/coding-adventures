# Venture screenshots

## Historical page

`historical-cern-project.png` is an 800×600 page viewport from Venture's
production `CairoBrowserHost`. The pinned 2,217-byte early Web document is
served under its original URL through the browser's resource-fetch boundary,
then goes through Venture navigation, parsing, layout, Cairo ASCII shaping,
glyph painting, and raster output. The frame shows readable serif text, the
World Wide Web heading, and the page's blue links. It is a page-only image; the
native/Mosaic browser chrome is outside this Cairo render surface.

The archived response body is checked in at
`code/packages/rust/venture-browser-cairo/tests/fixtures/cern-theproject-2013.txt`.
Its SHA-256 is recorded with the output image hash and host details in
`reproduction/capture-manifest.json`. The image uses the Linux host's requested
Times New Roman family recipe; Fontconfig reports Liberation Serif on the
capture machine. That Fontconfig output is a host diagnostic, not a face path
attested by Cairo. The live CERN URL was not fetched for the image; an audit
attempt returned HTTP 503.

### Reproduce

Needs Rust, Cairo development files and Fontconfig. From the repository root:

```sh
code/packages/rust/venture-browser-cairo/scripts/capture_historical_cern.sh target/venture-cern-capture
```

The script limits debug build output, writes the raw Venture PNG and creates a
manifest with source, platform, Cairo, font lookup and image digests. The
committed image is the same pixels losslessly recompressed with Pillow
`optimize=True`; compare decoded pixels to the raw PNG, not the file digest.

This is an incremental Linux baseline: printable 7-bit ASCII, left-to-right
static text, inline links with positive hit regions, and page scrolling after
resize. Its test checks all 25 pinned link targets, source whitespace across an
inline link, repeated-frame pixel equality, and changed pixels after scrolling.
It does not demonstrate link navigation, live fetching, Mosaic chrome, Unicode
shaping, JavaScript, or modern browser parity. Cairo's toy text API does not
provide kerning, ligatures, bidi, or complex-script shaping.

## Layout regression fixtures

The four smaller images below remain useful layout checks from
`venture-browser-visual-fixtures/examples/capture.rs`. They use
`DeterministicFont`, so their glyph shapes are placeholders and they are not
legible page captures.

```sh
cd code/packages/rust
cargo run -p venture-browser-visual-fixtures --example capture -- target/venture-visuals/default default
cargo run -p venture-browser-visual-fixtures --example capture -- target/venture-visuals/grid grid
cargo run -p venture-browser-visual-fixtures --example capture -- target/venture-visuals/positioned positioned
```

| Committed file | Capture output |
|---|---|
| `imported-css-and-inline.png` | `target/venture-visuals/default/initial-full.png` |
| `inline-images.png` | `target/venture-visuals/default/image-full.png` |
| `grid-areas.png` | `target/venture-visuals/grid/initial-full.png` |
| `positioned.png` | `target/venture-visuals/positioned/initial-full.png` |

Their output is recompressed losslessly. Each PNG also has a hidden
`.<name>.png.id.json` Forme sidecar; keep it when regenerating the image.
