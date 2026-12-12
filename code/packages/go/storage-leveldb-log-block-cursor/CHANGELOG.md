# Changelog

## Unreleased

- Add a detached single-block cursor for LevelDB physical fragments, including
  exact malformed-frame offsets, sticky codec errors, and zero trailer rules.
- Add an opt-in replay cursor for raw CRC-qualified type bytes and LevelDB short-trailer behavior.
