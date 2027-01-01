## [Unreleased] - KILN22 slice 4

### Changed
- `tsconfig.json` lists the sources by name ("files") instead of an "include"
  pattern, and `BUILD` checks the list against `src/`. Kiln's `dep:fuzz` action
  reads that list.
- `fuzzTarget` collects the edges of a passing call by skipping empty bytes of
  the coverage map instead of asking about all 65,536 edges. Same edges, same
  order, same report; on lz77's campaigns a call costs about a sixth as much.

