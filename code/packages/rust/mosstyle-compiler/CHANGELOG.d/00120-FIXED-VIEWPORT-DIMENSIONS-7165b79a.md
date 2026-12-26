### Fixed - viewport dimensions

- Preserve `vh`, `vw`, `vmin`, and `vmax` as dimension units instead of
  emitting invalid CSS such as `100 vh`. Discovered by the VisiCalc root app.

