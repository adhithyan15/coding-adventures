### fuzz targets on the in-repo engine

- `tests/fuzz_targets.rs` replaces the separate fuzz project: the parser and
  differential targets, run by the VER06 engine on stable Rust, with seeds in
  `tests/fuzz_seeds/`, sabotage controls and ignored ten-minute campaigns.
- `Options.probe`, unset in production, tells a test which parser branches ran.
