## Unreleased - raw change paths from git

- The revisions are closed with `--`, so files committed under the same names as the revisions can no longer make `git diff` refuse to answer.
- Change detection now reads `git diff --no-renames --name-only -z`, so paths arrive as raw, NUL-terminated bytes. Before, git C-quoted any path holding non-ASCII bytes, `"`, `\` or a control character; the quoted text matched no package prefix and the owning package was silently not selected (#20999).
- A rename now lists its old path as well as its new one, so the package a file left is rebuilt too.
- Git output is decoded as UTF-8 on every platform, and each argument is passed to git as given.

