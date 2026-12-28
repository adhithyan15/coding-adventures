## Unreleased lossless round trips (#24140)

### Security

- `to_states_json` writes each transition's `guard` and the guard declarations. They were
  dropped, so a guarded machine came back from a round trip unguarded and a
  plain `from_definition` ran it.
- `to_states_json` writes each transition's `matcher`. Only `on` was written, and
  `to_definition` labels a `range` or `one_of` edge `$any`, so the edge came
  back accepting any input.

### Changed

- When `matcher` says everything `on` does, only `matcher` is written, so a
  transducer exported with `to_definition` now has `matcher = ...` where it had
  `on = ...`. An `on` that contradicts its matcher is still written, and reading
  the document fails.
- `version`, `profile`, `runtime_min`, `done`, `includes`, `tokens`, `inputs`,
  `registers` and `fixtures` are written. They were dropped.
- Transducer transitions are written in definition order instead of being
  sorted. The first transition that fires wins, so sorting could move an
  unguarded fallback ahead of a guarded edge (F08). Other machine kinds are
  still sorted.

