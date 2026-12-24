## Unreleased - raw change paths from git

- The revisions are closed with `--`, so files committed under the same names as the revisions can no longer make `git diff` refuse to answer.
- Change detection passes `--no-renames` to `git diff`. Before, a file moved between packages listed only its new path, so the package it left was silently not selected (#20999).

