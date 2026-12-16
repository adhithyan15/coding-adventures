### Added
- `rust/warrant-bitblast` is a repository input consumer of `code/specs/hardware/**`, so an edit to a hardware `.warrant` document alone selects the crate whose differential and hardware tests read it (`rust/warrant-grammar` was already selected by any `.warrant`).
