- Denied the lossy `as`-cast Clippy lints, and restructured `Element::clone`
  so it has no `expect` and no unchecked arithmetic (VER15a
  rust.lossy-as-casts, panic-as-error-model, arithmetic-overflow-profile).
