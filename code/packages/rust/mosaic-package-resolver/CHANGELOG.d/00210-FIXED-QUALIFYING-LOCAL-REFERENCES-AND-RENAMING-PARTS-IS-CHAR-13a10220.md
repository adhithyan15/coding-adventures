### Fixed — qualifying local references and renaming parts is charged before it is written (#22373)

After binding, `substitute` writes the package name into the tree. Each
unqualified reference `C` to one of the package's own exports becomes
`pkg::P::C`, and a repeat mount suffixes every part with `-mN`. Neither
write was charged to `max_bytes`, and nothing bounded the name. 30,000
local references in a package named with 60,000 characters used 1.9 GB of
memory in 52 s, while only 60 KB was charged (HIGH, CWE-770/CWE-789).

- `local_ref_count` and `renamed_part_count` count what will be written,
  using the same tests the writes use. The mount is charged
  `(pkg:: + P + ::)` per local reference and the suffix per renamed part,
  and is refused before either is written if that does not fit.
- The package name itself is now at most 214 bytes
  (`mosaic-package-manifest`'s `MAX_PACKAGE_NAME_BYTES`). A package whose
  manifest names it longer is refused when the search path is read, and
  is reported as `PackageNotFound`.
- `PartRename` records are not charged. Each copies a part name already
  charged in the tree, plus names now bounded at 214 and 255 bytes.
- A mount's room in the tree (height and node count) is now checked
  before it qualifies or renames anything. Its review found that a
  mount refused by that check had already pushed its renames: 110,000
  of them, past `max_nodes`. The shape does not depend on names, so
  moving the check changes no result.

Two exact boundaries in `tests/bytes.rs` move by exactly the new charge:
- `Pair`'s two `Leaf` references, 2 × (7 + 16) bytes;
- the second `Shout`'s `body` → `body-m2`, 3 bytes.

The real apps still resolve under the default budget.

Tests: `tests/package_name.rs` (6):
- qualified references charged exactly, and an already-qualified one not
  charged again;
- repeat-mount suffixes charged exactly, for named parts only and not for
  a root the caller named;
- a name past the cap is never found;
- 20,000 local references under a 214-byte name are refused at 4 MiB and
  fit the default budget.
