## 2026-10-12 (controls preserve fill widths)

- Exact `width: 100%` declarations on `Input`, `HostInput`, and `HostButton`
  now lower to Qt Quick's native `Layout.fillWidth: true` contract (#17338).
- Other percentages, intrinsic widths, and controls whose states switch to a
  scalar width remain explicit degradations instead of being flattened into
  incorrect geometry.
- Journal's inverse style-degradation ratchet drops its now-stale Qt `width`
  pin while retaining the independently measured `min-height` gap.

