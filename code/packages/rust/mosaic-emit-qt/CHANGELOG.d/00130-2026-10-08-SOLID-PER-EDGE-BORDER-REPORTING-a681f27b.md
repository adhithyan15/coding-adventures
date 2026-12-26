## 2026-10-08 (solid per-edge border reporting)

- `border-{top,right,bottom,left}-style: solid` is now recorded as consumed
  when Qt emits the same positive-width edge strip. Unsupported, zero-width,
  and style-only declarations remain explicit degradations (#17098).

