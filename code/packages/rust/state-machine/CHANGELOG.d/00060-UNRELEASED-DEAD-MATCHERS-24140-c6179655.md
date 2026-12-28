## [Unreleased] - matchers that can never match (#24140)

### Changed

- Construction and import reject a reversed range (`ReversedRange`) and an
  empty one-of set (`EmptyOneOf`). Both used to leave a silently dead
  transition.

