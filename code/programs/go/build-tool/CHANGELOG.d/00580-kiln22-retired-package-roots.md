## A Kiln-retired package needs no BUILD file

- The orphan package-root scan accepts a root with no `BUILD` when its marker,
  `code/kiln/owners/<language>/<name>.json`, names it and says `retired`
  (KILN22 section 8.3). Unmarked, `shadow`, `native`, malformed, linked or
  unreadable markers leave the root refused, and so does an empty `BUILD`.
