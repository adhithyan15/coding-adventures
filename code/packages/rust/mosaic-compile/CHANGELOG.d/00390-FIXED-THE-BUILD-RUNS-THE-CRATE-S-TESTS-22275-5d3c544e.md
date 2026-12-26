### Fixed — the BUILD runs the crate's tests (#22275)

`BUILD` was `cargo build -p mosaic-compile`. So the crate's 16 unit and 18
integration tests ran in no build and no workflow, and a regression would
have landed unseen. It is now `cargo test -p mosaic-compile -- --nocapture`;
all 34 pass. The new CI-S17 gate (`code/scripts/rust_build_test_policy.py`)
fails any Rust crate whose tests no BUILD runs. Its tests restore this
crate's old BUILD in a copy as their negative control.

- Add an explicit default-off deferred XAML package experiment, routed through all exports, layout variants and project roots; reject it for other backends before emission. Existing builder calls remain eager.

