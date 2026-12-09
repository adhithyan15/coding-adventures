# Venture screenshots

Real captures of what the Venture browser engine renders today, shown on the
Venture product page (`data/venture.product`, field `screenshots`, PF01 section 7).
They are not mock-ups: each is the output of the `venture-browser-visual-fixtures`
`capture` example, which loads a fixture page through the real HTML, CSS, layout
and paint pipeline and rasterises it with `paint-vm-cairo`.

The fixtures draw text with a synthetic font, so the letter shapes are
placeholders. These are layout checks, not legible pages, and every caption says so.

## Reproduce

Needs a Rust toolchain and Cairo. Run from the repository root at the commit
recorded in `venture.product`:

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

The example writes uncompressed PNGs (about 115 KB each). The committed files are
the same pixels recompressed losslessly (Pillow `optimize=True`), which is why they
are a few KB. Compare decoded pixels, not file bytes.

Each PNG has a hidden `.<name>.png.id.json` sidecar holding its Forme logical id.
Keep it when replacing a picture: without it the build assigns a random id and two
clean builds stop being byte-identical.
