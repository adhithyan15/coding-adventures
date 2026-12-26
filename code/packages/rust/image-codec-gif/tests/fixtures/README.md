# GIF interoperability fixtures

Self round trips cannot find a bug the encoder and decoder share (#23224), so
these files tie both halves to implementations that are not this crate.

| Path | Written by | Read back by |
|------|------------|--------------|
| `independent/magick-*.gif` | ImageMagick 6.9.12-98 (its own GIF LZW; `lzw_minimum_code_size` 2 or 6) | Pillow 13.0.0, giflib 5.2.2 |
| `independent/pillow-*.gif` | Pillow 13.0.0 (`lzw_minimum_code_size` 8) | Pillow, giflib |
| `independent/*.gray` | Pillow's decoding, one byte per pixel | |
| `encoder/*.gif` | this crate's `encode_gif` of the matching `.gray` | Pillow, giflib |

`magick-4x16`, `magick-4x100` are the noise images of the #23224 report
(xorshift, seed 7). Widths reached, up to 12 bits, and the number of CLEAR
codes (more than one means the table filled) are asserted in `../interop.rs`.

## Regenerating

From the crate directory, with `python3` + Pillow, ImageMagick `convert` and
`libgif` installed:

```sh
python3 tests/fixtures/generate.py            # rewrites independent/
python3 tests/fixtures/generate.py --verify   # Pillow and giflib read encoder/
```

`encoder/` is deliberately not written by the script. If the encoder's output
changes on purpose, write `encode_gif` of each `.gray` image (R=G=B=value,
opaque) to `encoder/<name>.gif`, then run `--verify` before committing: the
test only pins the bytes, and `--verify` is what makes the pin meaningful.
