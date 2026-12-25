### Added — author-declared desktop window size (#14789)

Optional `[app]` metadata may now declare paired portable-range
`initial-window-width` and `initial-window-height` values. The validated
`WindowSize` is consumed by generated desktop project shells; omitting the
section preserves every backend's existing default.

