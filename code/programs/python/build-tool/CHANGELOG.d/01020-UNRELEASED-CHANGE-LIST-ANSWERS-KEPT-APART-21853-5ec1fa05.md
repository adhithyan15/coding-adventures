## Unreleased - change-list answers kept apart (#21853)

- `get_changed_files` now returns `None` when git gives no usable answer
  (the diff failed, timed out, or was cut short) and `[]` only when no file
  differs. Before, both were `[]`, so a branch with no changes took the
  hash-cache fallback, and a failure looked like "nothing changed" to any
  caller that took the list at its word.
- The CLI keeps the two apart, as the Go build tool does. An empty diff says
  "no files differ" and plans nothing. Only `None` takes the hash-cache
  fallback, and its message now says that a runner without a warm cache
  rebuilds every package.
- The `ci.yml` patch classifier skipped any line starting with `--- ` or
  `+++ `, even inside a hunk, where those are a removed `-- x` or an added
  `++ x`. Such an edit went unread: a hunk of only `--- runs-on: x` and
  `+++ runs-on: y` read as "no toolchain changed" instead of a shared edit.
  Only the file header (from `diff --git` to the first `@@`) is skipped now.
- The classifier split the patch with `str.splitlines()`, which also breaks
  at `\r`, `\x0b`, `\x0c`, `\x1c`-`\x1e`, `\x85`, U+2028 and U+2029. Git
  ends lines at `\n` only, so a `ci.yml` comment holding one of those
  followed by `diff --git x` read as a new file header and hid every later
  line of the hunk: a self-hosted job with write permissions read as
  "nothing to build". The patch is now split at `\n` only (a trailing `\r`
  from a CRLF checkout is dropped). A line holding any of the other
  characters makes the patch unreadable, a full rebuild, because YAML may
  break the line there even though git does not. So does a second file
  header after a hunk, which git never writes for a one-file patch.
- Local use: an empty diff now plans nothing, so with uncommitted edits and
  no commits ahead of the base, a run builds nothing. Commit first, or pass
  `--force`.
- The grafts test made `base` and the branch's first commit each other's
  ancestors. Git walks such a cycle by commit date, so the negative control
  failed whenever a second boundary fell between the commits. The graft
  now also gives that commit `base`'s old parent, which keeps the forged
  history a chain.

