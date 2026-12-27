# Preserve the H1 profiling driver

- Add an application example for unchanged H1 selection with short or full
  sampling, VM/adapter/PikeVM isolation, focused slow cases and ordinary
  accounting comparisons.
- Record the exact corpus identity, RE2 version, sampling, isolation and
  repeat-order requirements. No raw corpus patterns or timing gates are added.
- Keep file and clock access at the example boundary; reusable core interfaces
  and production matching behavior are unchanged.
