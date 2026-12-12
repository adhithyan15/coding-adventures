# Changelog

## Unreleased

- Add immutable replay of mapping publications and losses into a sorted set of
  current logical owners, preserving exact sequence cursor semantics.
- Replay filtered mapping projections at their original mixed-stream ranks.

- Added checkpoint-seeded mapping suffix replay with original publication identity.
