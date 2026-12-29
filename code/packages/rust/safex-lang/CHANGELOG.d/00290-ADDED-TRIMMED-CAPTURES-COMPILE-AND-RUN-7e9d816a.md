### Added — `, trimmed` captures compile and run

`capture NAME: X, trimmed` now lowers to the VM's `Trimmed` modifier instead of
returning `SFX-NYI-001`. A trimmed capture still cannot be compared
(`SFX-PRIM-007`).

The `magic_comment` example of SAFEX20 §5 is still refused as written
(`SFX-AMBIG-001`), because the check compares spans before trimming. A form that
requires the value to start at a non-whitespace character compiles and runs.
