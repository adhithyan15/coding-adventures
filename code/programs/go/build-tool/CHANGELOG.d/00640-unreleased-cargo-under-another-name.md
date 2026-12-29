## Unreleased

### Fixed

- A variable or `cross` standing for cargo (`$CARGO_BIN build -p x`,
  `$CARGO zigbuild -p x`, `cross build -p x`) gave no edge and no refusal. Such
  a command naming a crate is now refused.
