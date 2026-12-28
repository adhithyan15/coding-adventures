### [Unreleased] `du`, `realpath` and `cut` answer as GNU does (#24032)

#### Fixed

- `du` without `-s` listed only the top directory: an unset `-d` was read as 0.
- `du FILE` printed nothing.
- `du` on a missing operand printed nothing and succeeded.
- `du -s` with `-a` or `-d N` is refused as GNU refuses it (`-d 0` warns).
- `realpath` with neither `-e` nor `-m` failed when the last name was missing.
- `realpath` answers for an empty name in GNU's words, goes on to the other
  operands, and no longer ignores an empty `--relative-to`/`--relative-base`.
- `realpath` errors read as GNU's do, and a DIR that cannot be resolved is
  named once, before anything is printed.
- `cut -c` and `-b` wrote `null` between ranges.
