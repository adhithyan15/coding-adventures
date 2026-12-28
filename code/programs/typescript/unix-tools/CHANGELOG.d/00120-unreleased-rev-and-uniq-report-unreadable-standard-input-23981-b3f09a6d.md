### [Unreleased] `rev` and `uniq` report unreadable standard input (#23981)

#### Fixed

- When standard input cannot be read or decoded (`rev < somedir`, or input
  longer than the longest string), `rev` and `uniq` write `TOOL: -: reason` to
  standard error and exit 1. They used to exit 0 with no output.
