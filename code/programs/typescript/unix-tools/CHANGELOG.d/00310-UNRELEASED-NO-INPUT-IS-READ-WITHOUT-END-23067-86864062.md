### [Unreleased] No input is read without end, and no stack is printed (#23067)

#### Security

- `grep x /dev/zero` aborted out of memory, and every tool that read a whole
  file could be made to do the same. `grep`, `cmp`, `tee`, plain `cat`,
  `md5sum` and `sha256sum` now read a piece at a time. The others stop at
  256 MiB with "input too large" and status 2: `sort`, `join`, `comm`,
  `paste`, `uniq` and `diff` for any input, the rest for one that is not a
  regular file. `join` makes at most ten million pairs (CWE-400).
- `df` and `xargs`'s `echo` are started by an absolute path found on `PATH`,
  never by a bare name that Windows would look for here first (CWE-427).
  Not run on Windows. With no `PATH` at all, `/bin` and `/usr/bin` are
  searched, as before; an empty `PATH` finds nothing.
- A file that is also the output is not copied onto itself until the disk is
  full: `cat` and `grep` refuse it as GNU does, `tee` and `cmp` read only what
  it held to begin with.

#### Changed

- `head` stops reading once it has enough, so `yes | head` ends.
- A reader that goes away ends a tool silently with status 141. A write that
  fails otherwise prints `tool: write error: why` and gives status 1, where
  Node printed a stack trace or nothing.
- `grep` reports a file it cannot read, searches the rest and exits 2.
  `grep -m`, `-l` and `-L` stop reading as soon as they can.
- `env -C DIR` with no command is refused with 125, as in GNU.
- `cmp -l` lists the differences before the `EOF` message, as GNU does.
- `cat` with no option copies bytes as they are: it no longer rewrites what is
  not UTF-8, or adds a final newline.
