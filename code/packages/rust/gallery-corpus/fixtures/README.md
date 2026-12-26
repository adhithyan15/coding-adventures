# Toy Gallery reference fixtures (IC19 P0)

All fixtures are synthetic pictures drawn by this crate and carry no third-party content.

Every input here was written by an **independent encoder**, and every `.ppm`
(or `.pam`) is what an **independent decoder** read from the file of the same name. None of
this repository's codecs took part. `manifest.tsv` records the SHA-256 of each
file, so a silent change fails the tests.

| | files | written by | pixels read by | cross-checked with |
|---|---|---|---|---|
| `jpeg/` | 72 + 72 | `cjpeg`, libjpeg-turbo 2.1.5 | `djpeg -rgb -pnm`, libjpeg-turbo 2.1.5 (integer IDCT, fancy upsampling) | Pillow 13.0.0: identical |
| `gif/` (behaviour) | 2 + 2 | Pillow 13.0.0 | `giftopnm -image=1`, with `-alphaout=-` for the mask, netpbm 11.5.2 | Pillow 13.0.0: identical |
| `gif/` (LZW) | 11 + 11 | ImageMagick 6.9.12-98 `convert` | `gif2rgb -1`, giflib 5.2.2 | Pillow 13.0.0: identical |

Packages: `libjpeg-turbo-progs` 2.1.5-2ubuntu2, `giflib-tools`
5.2.2-1ubuntu1.2 (both unpacked with `dpkg-deb -x`, not installed).
Total size: 144 JPEG-side and 26 GIF-side files, about 240 KB with the manifest
(the IC19 budget is 2 MB, 64 KB per file).

## The JPEG matrix

Sampling {4:4:4, 4:2:2, 4:4:0, 4:2:0, 4:1:1, grey} x restart {none, every MCU,
every MCU row} x size {1x1, 9x7, 17x16, 33x29}, all quality 90. The source
pixel at `(x, y)` is `((7x + 3y) mod 256, (x^2 + y) mod 256, (11y + x^3) mod 256)`.

## The GIF set

Grey pictures of seeded noise (xorshift, seed 7), ramps and flats. Noise of
growing size makes the LZW code width grow from 3 or 9 bits up to 12, and the
100x100 case fills the table. Grey levels make `gif2rgb` output exact.

## Which program may judge a GIF

`gif2rgb` is **not** a safe reference. It composites every frame, writes the
palette colour where a pixel is transparent, and uses the last image's colour
table. It was used for the 11 LZW fixtures only, which have one opaque image
each, where it agrees with `giftopnm`. The live oracle (`--giftext`,
`--giftopnm`) reads the screen and the first image's position with `giftext`
and the pixels with `giftopnm -image=1`; transparent pixels keep their palette
colour and get alpha 0.

`djpeg` exit 2 means it decoded with warnings, exit 1 that it gave up; the
oracle reads both as "the reference says damaged".

The two behaviour fixtures are 9x7 with the palette black, white, red, green.
`gif-transparent-4c-9x7` has index `(x + 2y) mod 4` and index 3 transparent.
`gif-animated-4c-9x7` has a checkerboard, then the same with one red pixel.
Their `.pam` / `.ppm` hold exactly what `giftopnm` printed (colours, plus the
mask as the alpha byte for the transparent one).

## Regenerating

The sources are printed by this crate (`examples/source.rs`), which only draws
pictures. From `code/packages/rust/gallery-corpus`:

```sh
cargo run -q -p gallery-corpus --example source -- list |
while read -r id w h args; do
  case $id in
    jpeg-*)
      cargo run -q -p gallery-corpus --example source -- jpeg $w $h > /tmp/s.ppm
      cjpeg $args /tmp/s.ppm > fixtures/jpeg/$id.jpg
      djpeg -rgb -pnm fixtures/jpeg/$id.jpg > fixtures/jpeg/$id.ppm ;;
    gif-*)
      cargo run -q -p gallery-corpus --example source -- gif $id > /tmp/s.pgm
      convert /tmp/s.pgm GIF:fixtures/gif/$id.gif
      { printf 'P6\n%s %s\n255\n' $w $h; gif2rgb -1 fixtures/gif/$id.gif; } \
        > fixtures/gif/$id.ppm ;;
  esac
done
```

`cjpeg`'s arguments per case come from `JpegCase::cjpeg_args`, for example
`-quality 90 -sample 2x2 -restart 1B`. Each manifest line is
`id format input sha256sum(input) reference sha256sum(reference) width height yes twin`
where `twin` is the `-r0-` id for a restart case and `-` otherwise.

ImageMagick embeds no timestamp in GIF, and `cjpeg` embeds none, so the same
versions reproduce the same bytes.
