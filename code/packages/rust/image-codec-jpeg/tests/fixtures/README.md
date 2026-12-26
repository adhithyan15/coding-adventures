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

Of the first set, the files without a `.ppm` are progressive and arithmetic
(refused) or are listed again below.

## Other layouts, and damaged files

Each of these, unless the table says otherwise, has a `.ppm` from `djpeg -rgb` (libjpeg-turbo 2.1.5), identical
with `JSIMD_FORCENONE=1` and to Pillow 13.0.0 with `LOAD_TRUNCATED_IMAGES`.

```sh
cjpeg -grayscale -quality 85 -restart 3B mix.ppm > gray_restart.jpg
cjpeg -rgb -sample 2x2,1x1,1x1 mix.ppm > rgb_420.jpg
cjpeg -sample 4x2|1x4|3x1|3x2 mix.ppm > sample_*.jpg
cjpeg -sample 1x1,2x2,2x2 mix.ppm > luma_subsampled.jpg
cjpeg -quality 5 mix.ppm > sof1_16bit.jpg
```

Damaged files are byte edits of `mix_420.jpg` (`cut_*`, `early_eoi`,
`junk_*`, `bad_huffman`, `odd_sos_parameters`), of `grayscale.jpg`
(`cut_gray`) and of `restart_444_every_mcu.jpg` (`rst_*`):

| name | edit |
|---|---|
| cut_no_scan, cut_first_byte | cut after the SOS segment, and one byte later |
| cut_quarter, cut_half, cut_late | cut 1/4, 1/2, 9/10 into the scan |
| cut_no_eoi, cut_mid_eoi | the last 2 bytes, or 1 byte, removed |
| early_eoi | cut half way, then `FF D9` |
| junk_before_eoi, junk_in_header | stray bytes before `FF D9`, or before DQT |
| bad_huffman | `FF 00` three times in the middle of the scan |
| odd_sos_parameters | `Ss` set to 1 |
| rst_ahead, rst_behind, rst_far | the fourth restart marker renumbered +1, -1, +4 |
| rst_ahead_two, rst_ahead_three, rst_behind_two, rst_behind_three | the fourth restart marker renumbered +2, +3, -2, -3; `.ppm` from Pillow 13.0.0 (`LOAD_TRUNCATED_IMAGES`), which reproduces the other `rst_*.ppm` byte for byte |
| rst_missing, rst_doubled | the sixth marker removed, or repeated |
| rst_cut | cut inside a marker |
| rst_without_dri | the DRI segment removed |
