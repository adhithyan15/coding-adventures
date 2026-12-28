### Removed

- The post-parse repair that matched one corpus page by a phrase in its text.
  No parser code may recognise a test input (BR02 §3). `tricky01.dat:8` is now
  a declared expected failure.

### Changed

- Two recorded trees in `tree-recovery-paths.dat` (cases 1 and 87, both
  variants of that page) now show what the parser builds without the repair.
