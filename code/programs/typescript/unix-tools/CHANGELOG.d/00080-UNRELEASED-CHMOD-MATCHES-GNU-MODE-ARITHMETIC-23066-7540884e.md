### [Unreleased] chmod matches GNU mode arithmetic; cp checks the kind first (#23066)

#### Fixed

- `cp -R` checks that the directory it just made is still a directory before
  changing its mode; a file swapped in under that name is no longer chmodded.
- `=NNN` sets exactly `NNN`, clearing a directory's set-id bits as GNU does.
- A symbolic `=` keeps a directory's set-id bits unless `s` names them.
- `t` sets the sticky bit only when `ugoa` is empty or includes `o` or `a`.
- Octal modes may have leading zeros; five digits also clear a directory's
  set-id bits. An octal action may follow other actions (`+x+022`).

#### Added

- A recording of GNU coreutils 9.4 chmod over about 1700 seeded cases, replayed
  by `tests/chmod-oracle.test.ts`. Re-record with
  `scripts/record-chmod-oracle.mjs`.
