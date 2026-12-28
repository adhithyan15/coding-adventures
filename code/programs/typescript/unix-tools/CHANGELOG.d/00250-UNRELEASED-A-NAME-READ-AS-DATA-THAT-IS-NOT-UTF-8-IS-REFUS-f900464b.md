### [Unreleased] A name read as data that is not UTF-8 is refused (#24028)

#### Security

- `xargs` (standard input and `-a`) ran the command on the look-alike
  `caf<U+FFFD>` when it was given `caf<byte E9>`. It now runs nothing.
- `du`, `ls` and `diff` read the look-alike in place of such a directory entry.
  They now report it, leave it out and exit non-zero.
- `tar -x` and `-t` read header names as ASCII, which drops the high bit, so
  `caf<byte E9>` became `cafi`. Names are now read as UTF-8, and one that is
  not UTF-8, or holds U+FFFD, rejects the archive (`-t` skips it).
- `tar -c` refuses such a directory entry or link target before looking at it.
- `env`, `xargs` and `df` no longer look a program up on a `PATH` that holds
  U+FFFD: the look-alike directory's program was run.
