---
category: Security boundaries
---

# Checking where a program lookup ends does not check who chose the program

The TypeScript build tool resolved its `PATH` entry and the git file with
`realpath` and refused results inside the repository. Two layouts still passed:
`/opt/bin/git -> repo/tools/git -> /tmp/x`, and `PATH` `/x/link/out` with
`/x/link -> repo` and `repo/out -> /tmp`. Both end outside the repository, and
in both the repository chose the program. `realpath` hides the middle of the
chain. The Go, Python and Ruby ports had already learned this; the hardening
was ported to TypeScript without it.

Walk the found path one name and one symlink hop at a time and check every
directory a name is read from. When a guard is ported across languages, port
the reference's negative tests with it and run them against the port.
