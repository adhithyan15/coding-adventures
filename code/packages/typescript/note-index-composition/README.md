# `@coding-adventures/note-index-composition`

Composer package (`*-composition`, `VER37` §2.3, §9.1 / `VER39` §3) binding `@coding-adventures/filesystem-memory-implementation` to `@coding-adventures/note-index`.

- **Sub-millisecond compositional cutoff:** Verifies `filesystem-memory-implementation.warrant.cert` against `warrant.capabilities` in `< 1 ms` without re-running implementation conformance, fuzzing, or `constraint-vm` solving.
- **Least-authority partial views everywhere:** Uses `FileSystemSeedView` (`create`) and `FileSystemWriteSeedView` (`makeDir`, `writeFile`) during seeding, and delegates only `FileSystemReadView` (`readDir`, `readFile`) to `note-index`.
