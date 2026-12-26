## [Unreleased]

### Added

- Lower typed `add_u4` with `CLC; ADD` to preserve Nib's independent modulo-16
  operation semantics. Add Route-B source-to-simulator canaries for overflow,
  prior-carry clearing, constant return, and wide-immediate refusal.

