## [Unreleased] - KILN22 slice 4: the Warrant name check fails closed

### Fixed
- A line that looks like a block's opening but cannot be read as one fails
  `warrant-names` instead of being skipped, and so does a block name used
  twice.
- Two tests with one Warrant name, a test of the other kind, and a
  `warrant ...` test in an action with no Warrant file are refused.
- Once a package has a Warrant file, `unit` and `property` must declare it.
