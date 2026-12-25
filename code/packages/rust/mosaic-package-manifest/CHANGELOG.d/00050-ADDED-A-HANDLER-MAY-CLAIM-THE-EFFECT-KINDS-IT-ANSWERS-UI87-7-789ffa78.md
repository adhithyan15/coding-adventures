### Added — a handler may claim the effect kinds it answers (UI87 §7.2)

`[host_effects].handlers` entries take an optional `kinds` list
(`kinds = ["importAnki", "files.save"]`). The generated entry point routes a
claimed kind to the package's handler and a standard kind to Mosaic's platform
library; without `kinds` a handler keeps the original meaning. Each kind must be
a dotted name (`files.save`, `importAnki`) listed once, and the list may not be
empty, because kinds are written into generated source as string literals
(`InvalidHostEffectKind` otherwise).

