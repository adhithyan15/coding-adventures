## Unreleased

### Fixed
- **A property's `/miter` row must be `sat-drat` (ING05 B5 review, #21581).** A comb brick claim
  now refuses a `<P>/<property>/miter` row of any other method, as it already did for
  `<P>/miter`, so an enumeration row cannot stand in for the SAT proof. Mirrored in
  `ca-assurance-report`.
