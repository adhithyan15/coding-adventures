### Added — `, trimmed` captures compile and run

`capture NAME: X, trimmed` now lowers to the VM's `Trimmed` modifier instead of
returning `SFX-NYI-001`. A trimmed capture still cannot be compared
(`SFX-PRIM-007`).

The `magic_comment` example of SAFEX20 §5 is still refused as written
(`SFX-AMBIG-001`), because the check compares spans before trimming. A form that
requires the value to start at a character that is not a space compiles and
runs. It excludes `" "`, not `whitespace`, so that a value behind a tab is not
lost. Spaces alone leave the value absent; a tab alone gives the empty text.
