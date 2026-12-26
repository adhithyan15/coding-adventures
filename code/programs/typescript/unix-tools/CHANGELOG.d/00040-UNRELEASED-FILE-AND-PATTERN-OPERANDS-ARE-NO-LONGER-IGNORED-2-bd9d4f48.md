## Unreleased: file and pattern operands are no longer ignored (#23043)

- `chmod`, `chown`, `cmp`, `cp`, `diff`, `env`, `grep`, `join`, `ls`, `mv`,
  `split` and `xargs` read `result.args`, but the parser returns
  `result.arguments`, so every file, pattern or command named on the command
  line was silently dropped. All tools now read operands through `operands()`
  in `src/unix-parser.ts`.
- `xargs` with no command still runs `echo`: an omitted command arrives as an
  empty list, not as a missing value.
- `env NAME=VALUE command arg...` runs the command directly, without a shell,
  so an argument such as `a; rm x` reaches the program unchanged. A command
  that is not found exits 127.
- Security (CWE-78): `xargs` ran its command line through a shell, so input
  such as `$(touch x)` was executed. It now starts the program directly, one
  argument per item. `buildCommands` returns argument arrays, and
  `executeCommand` takes one.
- `diff a b` prints normal format; it printed unified, because a flag's
  default looked like the flag being given. `-u` now works without a number,
  `-U NUM` is new, and `--unified=NUM` still works. Likewise `-c` no longer
  needs a number, `-C NUM` is new, and `--context=NUM` still works.
- Security (CWE-78): `df` quoted its path operands into a shell command, so
  `df '$(touch x)'` executed it. It now starts `df` directly, with `--` before
  the paths, and says so when there is no `df` instead of printing an empty
  table.
- `xargs` stops reading its own options at the command name, as POSIX
  requires: `xargs grep -n x` passes `-n x` to `grep`.
- **`chmod`, `chown`, `cp`, `mv` and `split` are switched off.** With operands
  reaching them they can destroy files, so each prints
  `disabled pending safety fixes (see #23066)` and exits 2 before touching
  anything. `--help` and `--version` work.
- `xargs -I` takes whole lines, so `my file` is one name, not two.
- `xargs` refuses `-p`, `-E`, `-L`, `-P`, `-s` and `-x`, and `grep` refuses `-e` and `-f`.
  They were accepted and ignored.
- `xargs` commands write straight to its standard output and error, so long
  output is no longer cut off or lost. An argument list the system will not
  take is reported.
- `xargs` stops with "unmatched single quote" (or double) and runs nothing,
  instead of dropping the quote and joining the following lines to the item.
- `xargs` reads items as GNU does: a backslash inside quotes is literal, and
  only space, tab and newline separate items, so a name holding a no-break
  space stays whole.
- `xargs` exits as GNU xargs does: 123 if a command fails, 124 on status 255,
  125 on a signal, 126 or 127 if it cannot be run or is not found. All but 123
  stop it at once.
- `tests/operands.test.ts` runs each affected tool as a program, and `BUILD`
  runs it.
- `@types/node` is a dev dependency, so `tsc --noEmit` can check the sources.
