---
category: BUILD files & dependency management
---

# Git quotes unusual paths unless you ask for -z, so change detection silently skips their packages

With the default `core.quotePath=true`, `git diff --name-only` prints a path
holding non-ASCII bytes, `"`, `\` or a control character wrapped in quotes and
C-escaped. A prefix match against package directories then fails without any
error. Eight build-tool ports had this (issue #20999).

Read git paths with `-z`, split on NUL, and never trim. Add `--no-renames` when
both sides of a move matter.

### Testing it on any platform

NTFS cannot hold a newline or a double quote in a file name, but git's object
database can. Describe the repository as a `git fast-import` stream with
C-quoted paths and set `core.protectNTFS=false` in that throwaway repository.
Nothing has to be checked out.
