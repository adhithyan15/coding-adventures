### [Unreleased] An argument that is not UTF-8 is refused, not substituted (#24007)

#### Fixed

- Node decodes a command line as UTF-8, so a name with other bytes arrived with
  U+FFFD in their place and a tool could read, delete or modify a different
  file from the one named. `Parser.parse()`, which every tool goes through, now
  refuses any operand or option value used as a file name that holds U+FFFD,
  and nothing is opened, created or changed. A name that really holds U+FFFD is
  refused too. Text such as `echo`'s strings and `grep`'s pattern is unaffected.
