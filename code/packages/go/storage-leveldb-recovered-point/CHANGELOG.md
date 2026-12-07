# Changelog

## Unreleased

- Resolve read-only snapshot points from recovered WAL runs before falling
  back to manifest-declared table files.
- Preserve source and winning file identity while forwarding lower errors and
  detached point values.
