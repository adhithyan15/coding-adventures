## [Unreleased] - KILN22 slice 4

### Changed
- `tsconfig.json` lists the sources by name ("files") instead of an "include"
  pattern, and `BUILD` checks the list against `src/`. Kiln's `dep:pbt` action
  reads that list.

