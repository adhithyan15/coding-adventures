## 2026-12-26 - no links followed, input limits, staged output, strict names

- **Changed:** `--output-dir` must not exist. An existing empty directory is now
  refused too.
- A symbolic link or junction at the destination is refused (CWE-59). Before,
  a link to an empty directory was followed.
- Files are written to an exclusively created staging directory and renamed into
  place, so a failed write leaves no partial package (CWE-703).
- A language spec is limited to 1 MiB and 10,000 keywords, and each keyword or
  comment marker to 256 characters (CWE-400, CWE-770). The limits are
  injectable.
- `languageName` must match `^[A-Za-z0-9][A-Za-z0-9 _.+#-]{0,63}$` and is
  escaped in the generated README and changelog (CWE-79).

