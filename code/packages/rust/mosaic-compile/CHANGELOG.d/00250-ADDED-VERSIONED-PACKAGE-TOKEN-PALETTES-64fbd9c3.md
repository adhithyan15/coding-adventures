### Added - versioned package token palettes

Package mode accepts `--token-palette <JSON>`. Schema-v1 palettes provide
global token values plus optional per-backend overrides, and are applied to the
app package and all referenced Mosaic packages before native emission.

