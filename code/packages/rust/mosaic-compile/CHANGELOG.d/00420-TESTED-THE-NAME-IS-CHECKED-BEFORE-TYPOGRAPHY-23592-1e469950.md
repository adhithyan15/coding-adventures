### Tested — the component name is checked before typography (#23592)

`tests/emitter_name_mismatch.rs` gives every entry point a layout that both
names another component and has an unusable `font-size`, and requires the
name refusal.
