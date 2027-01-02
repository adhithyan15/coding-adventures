## [Unreleased] - annotations in output; no weakest-link trust

- **Breaking:** citations no longer have a `"trust"` field; author annotations
  appear as `"annotations":{...}` (omitted when empty), in the CLI and the
  formula audit.
- `--explain` prints ` @key("value")` after a citation, and the decision line
  no longer ends in `; trust X`. `[unattributed]` now means only "no source".
- A sensitive run withholds every annotation value, and lex/parse/compile error
  text.
- `--explain` also escapes zero-width characters and the Unicode line and
  paragraph separators in cited and annotation text.
