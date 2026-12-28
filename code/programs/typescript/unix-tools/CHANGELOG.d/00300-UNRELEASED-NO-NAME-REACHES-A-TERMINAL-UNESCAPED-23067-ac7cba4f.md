### [Unreleased] No name reaches a terminal unescaped (#23067)

#### Security

- File names and operands were written raw into messages and some listings, so
  a name could drive the terminal or reorder text (CWE-117/150). Messages now
  quote names as GNU does (`'a'$'\033''b'`), and escape C0, DEL, C1 and the
  bidirectional controls. Standard error has a last escaping step besides.
- `ls` quotes names when standard output is a terminal; `tar -c -v`, `-t` and
  `-tv` escape them always; `xargs -t` quotes each word; `diff` headers are
  C-quoted; `wc` quotes a name holding a newline; `df` shows controls as `?`.
  Other listings and all file contents are written as they are.
- Unlike GNU, `du`, `realpath`, `grep` file names, `head`/`tail` headers and
  the `md5sum`/`sha256sum` name column are quoted when standard output is a
  terminal. What goes to a pipe or a file is unchanged.

#### Fixed

- An error no tool caught no longer prints Node's stack trace, which carried
  the message as it was: both guards report one escaped line and exit 1.
  `xargs -a` on a missing file or a directory says why.
- A name holding `'` and `!` is no longer put in double quotes, where an
  interactive shell would expand the `!`.
- Errors name the real cause: `grep` no longer calls a directory or a locked
  file missing, and system messages read as GNU's ("Is a directory").
- `env -C` on a bad directory blames the directory and exits 125, not the
  program with 127; a program that cannot be run is now reported.
- `env V=VALUE` with a newline in VALUE was run as a command.
