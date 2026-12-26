# Reference fixtures

Every `.jpg` here was written by an **independent encoder**, and every `.ppm`
is what an **independent decoder** reads from the `.jpg` of the same name.

- `cjpeg` and `djpeg`: libjpeg-turbo 2.1.5 (Ubuntu package
  `libjpeg-turbo-progs` 2.1.5-2ubuntu2), default settings, so integer IDCT and
  "fancy" chroma upsampling.
- `oneq.jpg` and `pillow420.jpg`: Pillow 13.0.0.
- All `.ppm` files were also compared with Pillow 13.0.0's decode of the same
  `.jpg`: they are identical.

## Source images

Each source pixel at `(x, y)` is
`((7x + 3y) mod 256, (x^2 + y) mod 256, (11y + x^3) mod 256)`, chosen for sharp
colour changes so that a wrong upsampling filter shows up.

| name | size |
|---|---|
| mix, oneq, pillow420 | 33x29 |
| w1, w3, w4, w5 | 1x1, 3x5, 4x3, 5x2 |
| w16 | 17x16 |

## Commands

```sh
cjpeg -quality 90 -sample 1x1|2x1|1x2|2x2 mix.ppm > mix_444|422|440|420.jpg
cjpeg -quality 95 -sample 2x1|1x2|2x2 wN.ppm > wN_422|440|420.jpg
cjpeg -quality 85 -sample 1x1 -restart 1B mix.ppm > restart_444_every_mcu.jpg
cjpeg -quality 85 -sample 2x2 -restart 4B mix.ppm > restart_420_4mcus.jpg
cjpeg -quality 85 -sample 2x1 -restart 1  mix.ppm > restart_422_row.jpg
cjpeg -quality 75 -sample 2x2 -optimize   mix.ppm > optimized_420.jpg
cjpeg -quality 100 -sample 2x2            mix.ppm > q100_420.jpg
cjpeg -progressive|-grayscale|-rgb|-arithmetic mix.ppm > ...jpg
cjpeg -sample 4x1 mix.ppm > sample_411.jpg
djpeg name.jpg > name.ppm
```

```python
src.save('oneq.jpg', subsampling=0, qtables=[[16] * 64])   # one shared table
src.save('pillow420.jpg', subsampling=2, quality=90)
```

The files without a `.ppm` use features this decoder refuses.
