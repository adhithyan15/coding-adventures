# ADL prelude PIF fixture inputs

Register the committed PIF prelude and `adl.core` fixture as exact repository
inputs for `rust/adl-prelude`. Editing either fixture now selects the package's
kernel and printer tests and changes its fallback cache key; unrelated PIF
files remain outside that input boundary.
