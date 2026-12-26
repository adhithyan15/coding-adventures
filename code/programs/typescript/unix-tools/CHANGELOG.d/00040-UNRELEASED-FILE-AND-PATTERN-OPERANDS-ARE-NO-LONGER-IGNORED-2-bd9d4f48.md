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
- `tests/operands.test.ts` runs each affected tool as a program, and `BUILD`
  runs it.
- `@types/node` is a dev dependency, so `tsc --noEmit` can check the sources.
