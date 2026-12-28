### [Unreleased] Options are honoured or refused, never ignored (#23990)

#### Added

- `uniq -D` and `--all-repeated[=none|prepend|separate]`, following GNU:
  `-c` with it is an error, and `-u` leaves out the last line of each group.
- `df -a`, `-i`, `-B SIZE`, `-l`, `-P`, `-t TYPE`, `-x TYPE` and `--total`,
  which were accepted and ignored. `-t` and `-x` may be repeated. All but `-P`
  are refused outside Linux.

#### Fixed

- `md5sum -c` and `sha256sum -c` exited 0 on a list with no checksum lines.
  They now report `no properly formatted checksum lines found` and exit 1.
- `df` with no `df` binary said `df: df: command not found`.
- `df` dropped, without a word, a row it could not parse. It now reports it.
