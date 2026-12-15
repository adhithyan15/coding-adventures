- Drive the redirected-page Cairo pixel acceptance test with the real Linux
  Cairo text backend (`text-native-cairo`, a Linux-only dev-dependency). The
  Linux painter now accepts only Cairo-domain glyph bindings, so the fake
  shaper's `fake:mosaic` glyphs are rejected at raster time; other hosts keep
  the deterministic fakes.
