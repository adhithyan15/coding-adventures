### [Unreleased] An argument that is not UTF-8 is refused, not substituted (#24007)

#### Fixed

- Node decodes a command line as UTF-8, so a name with other bytes arrived with
  U+FFFD in their place and a tool could read, delete or modify a different
  file from the one named. `Parser.parse()`, which every tool goes through, now
  refuses any operand or option value used as a file name that holds U+FFFD,
  and nothing is opened, created or changed. A name that really holds U+FFFD is
  refused too. Text such as `echo`'s strings and `grep`'s pattern is unaffected.
- `xargs -d` is checked too: a raw delimiter byte split standard input at every
  byte that was not UTF-8, so `xargs rm` could remove files nobody named.
- A working directory whose name is not UTF-8 no longer leads into a look-alike.
  `env` passes a directory to the program only for `-C`. `tar -c` and `-x`
  refuse unless `-C` is absolute; `realpath` refuses relative paths, and `pwd`
  refuses. `realpath`, `pwd` and `tar -x` also refuse a symbolic link that leads
  to such a name.
- `tar -x`, `realpath` and `pwd` follow links with `realpathSync.native`. Plain
  `realpathSync` walked on from a decoded link target, so a link inside a
  look-alike directory could lead `tar -C` to write there undetected.
