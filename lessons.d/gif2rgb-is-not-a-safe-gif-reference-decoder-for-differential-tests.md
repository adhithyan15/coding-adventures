---
category: Testing & coverage
---

# gif2rgb is not a safe GIF reference decoder for differential tests

`gif2rgb -1` composites every frame of an animation, writes the palette colour
where a pixel is transparent, and applies the last image's colour table to the
whole screen. Fixtures with one opaque image agree with it, so a test suite
looks green; real files then give false mismatches.

Use `giftopnm -image=1` (netpbm) for the colours, `-alphaout=-` for the
transparency mask, and `giftext` for the image's position on the screen. Keep a
transparent and a two-frame fixture in any GIF oracle set, so the choice of
reference is itself tested.
