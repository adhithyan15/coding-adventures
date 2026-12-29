---
category: BUILD files & dependency management
---

# A BUILD cleanup trap with relative paths is defeated by a cd on the same line

### What went wrong

A `BUILD` line was given `trap 'rm -f target/release/lib...' EXIT` so that a
test-only library would be deleted even when the tests failed. The same line
ran `cd tests && busted ...`. The trap runs in the shell's *current*
directory, so it looked under `tests/`, `rm -f` said nothing, and the library
stayed. The run was green. Only listing the directory after a deliberately
failing test showed it.

### What to do

- Run the `cd` in a subshell, `(cd tests && ...)`, or give the trap absolute
  paths (`"$PWD/..."`, `"%CD%\..."` on Windows, filled in before the line
  runs). The same holds for `pushd` with a cleanup on the failure branch.
- Prove a cleanup by making the step fail and looking for the file. `rm -f`
  and `del` of a path that is not there report success.
- Each `BUILD` line is its own shell: a trap covers only its own line, so the
  build that makes the artifact and everything that uses it must be on it.
