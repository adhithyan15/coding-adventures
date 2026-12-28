### Fixed: Straight-alpha interpolation

- Bilinear and bicubic sampling now weight premultiplied linear-light
  colors by coverage before returning straight RGBA. Transparent RGB
  cannot bleed into samples, and zero-alpha blended results are canonical.

