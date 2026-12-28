### [Unreleased] Checksum lists: comments, and escaped names (#23998, #23067)

#### Fixed

- `md5sum -c` and `sha256sum -c` counted `#` comment lines as badly formatted,
  so `--strict` failed on lists GNU accepts. They are now skipped. A list of
  only comments still has no properly formatted checksum lines.
- Both now read lists with CRLF line endings, as GNU does.
- The `-w` warning, the `OK` / `FAILED` lines and the file error messages
  printed control characters from a list or a file name straight to the
  terminal (CWE-150). They are now escaped. In the report, a name that needed
  escaping is marked with a leading `\`, as GNU marks one.
- A name holding a newline, carriage return or backslash is now hashed to an
  escaped line starting with `\`, as GNU writes it (not under `-z`), and `-c`
  reads it back. A `\` line with an unknown escape is a badly formatted line.
