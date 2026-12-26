## Unreleased

- Properties DC-P1 to DC-P9 with mutants, hostile-value tests and a weakness
  matrix.
- `BUILD` checks the `no_std` claim on a target without `std`.
- Every fact can say "unknown", and the default is unknown throughout:
  authenticator and network are `Presence`, `FormFactor` gains `Unknown`,
  and `cameras` is `None` when they could not be listed.
