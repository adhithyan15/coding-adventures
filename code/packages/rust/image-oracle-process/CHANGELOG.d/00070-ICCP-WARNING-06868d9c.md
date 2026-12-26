## [Unreleased] - excused iCCP warning (image-oracle-process)

- One libpng warning no longer makes a PNG case inconclusive: `pngtopam` whose
  standard error is exactly `libpng warning: iCCP: known incorrect sRGB
  profile`. Every other output on standard error still does.
