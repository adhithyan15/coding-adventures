### [Unreleased] Every tool reports unreadable standard input (#23994)

#### Fixed

- `cat`, `cut`, `expand`, `fold`, `head`, `md5sum`, `nl`, `paste`,
  `sha256sum`, `sort`, `tail`, `tee`, `tr`, `unexpand` and `wc` no longer exit
  0 with no message when standard input cannot be read or decoded
  (`cat < somedir`). They write `TOOL: -: reason` to standard error, with
  control characters escaped, and exit 1. Other operands are still processed.
- `tee` copies bytes rather than decoding them as UTF-8, so binary input is no
  longer altered. When its input cannot be read it still opens its files, as
  GNU `tee` does.

#### Changed

- One reader, `readStandardInput` in `tool-io.ts`, serves all of these as well
  as `rev` and `uniq`.
