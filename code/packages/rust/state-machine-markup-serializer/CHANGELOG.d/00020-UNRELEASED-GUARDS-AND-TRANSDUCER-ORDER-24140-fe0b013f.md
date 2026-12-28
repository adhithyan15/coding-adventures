## Unreleased guards and transducer order (#24140)

### Security

- `to_states_toml` writes `[[guards]]` tables and each transition's `guard`. They were
  dropped, so a guarded machine came back from a round trip unguarded and a
  plain `from_definition` ran it.

### Changed

- Transducer transitions are written in definition order instead of being
  sorted. The first transition that fires wins, so sorting could move an
  unguarded fallback ahead of a guarded edge (F08). Other machine kinds are
  still sorted.

