---
category: Compiler / VM / language pipeline
---

# Discover specification filenames before composing numbered names

The Perl release audit tried to open a guessed
`LANG82-perl-release-grammar-inventory.md` filename. The actual contract is
`LANG82-perl-release-grammars.md`; the read failed before any edits.
Discover the checked-in filename with `rg --files code/specs` or `git ls-tree`
before constructing a numbered spec path. Reuse the discovered path for reads
and edits so a plausible invented name cannot create a parallel contract.

The BVM01 conformance-corpus spec repeated the same mistake at the identifier
level: it selected `BVM07` without scanning the complete BVM family, colliding
with the existing Arduino UNO R4 WiFi inventory. Before assigning a numbered
spec ID, inspect all matching files and the spec index, including reserved IDs
(`BVM08` was already reserved for the virtual server); the corpus contract was
moved to `BVM09` after review found the collision.

Repeat during PREP01 octal selection: a guessed `PREP01-token-preprocessor.md`
read failed. `git ls-tree` resolved the actual
`PREP01-generic-source-preprocessor.md` before any implementation edits.
