# Changelog

## Unreleased

- Add an ordered LevelDB-style SST table-index payload encoder with one restart
  point per opaque separator key and a checked block-handle value.
- Preserve lower typed refusals and return owned output only after the complete
  restart block has been built.
- Add checked index decoding with per-entry restart validation, exact handle
  consumption, detached opaque keys and nil-on-error results.
