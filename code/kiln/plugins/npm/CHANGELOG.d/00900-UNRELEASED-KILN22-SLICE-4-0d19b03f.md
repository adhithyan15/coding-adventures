## [Unreleased] - KILN22 slice 4

### Added
- A package may split its tests over several test actions: each test file on
  disk must be run by some action, not by every one.
- New rule `warrant-names` (KILN22 section 10.4): an action that declares a
  Warrant file has exactly one test per `example` (the `unit` action) or
  `claim` (the `property` action), named after it.

