## Unreleased

- Fix (CWE-20): event `button`, `pointerId`, `clientX`, `clientY` and
  `control.setRect` accepted NaN and the infinities, and `-0` was stored as
  written. Each numeric position now has one documented rule; `-0` becomes `0`.
