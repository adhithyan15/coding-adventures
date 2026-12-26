### List every Kiln input and output in KILN22

- r5: add owner decisions P28-P30. The change log lists every package file as `@file:<path>` and every action input and output by exact path; a removed file is tombstoned, then deleted; the Python and Go reducers fold tombstones against shared replay vectors.
- Add the judge rules `undeclared-file`, `declared-file-missing` and `tombstoned-file-present`, run on every gate run, and `compile-list-mismatch`: `tsc` gets exactly the declared list, never `include` globs or import reachability.
- Set the interim `tsconfig` `files` rule for packages not yet on Kiln.
- Write in slice 1d's tracked-file `Lister`/`Reader`, `{tmp}` coverage file, single TAP summary counts and built-up environment, and record the build tool's missing edges for `code/kiln/plugins/npm`. Specification only; no code.
