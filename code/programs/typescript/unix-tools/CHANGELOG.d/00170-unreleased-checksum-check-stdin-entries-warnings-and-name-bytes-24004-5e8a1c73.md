### [Unreleased] `-c`: entries named `-`, summary warnings, name bytes (#24004)

#### Fixed

- `md5sum -c` and `sha256sum -c` read the file `./-` for an entry named `-`, so
  a planted file of that name could be reported `-: OK`. They now read standard
  input, as GNU does. In a list that itself came from standard input, such a
  line is improperly formatted.
- List names were decoded as UTF-8, so a name with other bytes opened a
  different file, the one spelt with U+FFFD. Lists are now read byte for byte
  and the very bytes of a name are opened. A name that is not UTF-8 is shown
  escaped (`\xNN`, behind a leading `\`). On Windows, whose names cannot hold
  such bytes, it is refused and counted as unreadable.

#### Added

- GNU's summary warnings for improperly formatted lines, unreadable files and
  checksums that did not match, silenced by `--status`.
- The `name: FAILED open or read` line for a listed file that cannot be read.

#### Changed

- The reason a listed file cannot be read is the real one (not always "No such
  file or directory"), and is printed under `--status` too, as in GNU.
- A line of only spaces or tabs now counts as improperly formatted, as in GNU.
  An empty line is still ignored.
