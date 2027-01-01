# `@coding-adventures/note-index`

Consumer package for the `VER37` §9 / `VER39` pilot.

- **Capability-projected read-only authority (`warrant.capabilities`):** Declares `view FileSystemReadView of port FileSystem` with `ops: readDir, readFile`. `buildNoteIndex` accepts `FileSystemReadView`, on which `writeFile`, `makeDir`, `removeFile`, and `stat` do not exist statically or dynamically.
- **Zero implementation coupling:** Has no dependency edge to `filesystem-memory-implementation` and is tested strictly against `filesystem-test-kit` shattering doubles across 6 mandatory schedules and 64 random seeds.
