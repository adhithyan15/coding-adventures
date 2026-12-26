# The LuaRocks lock follows package-local scripts (#22497)

The `global:luarocks-tree` lock was derived from BUILD command text only.
`lua/microbenchmark` (`sh tools/build.sh`, which runs `luarocks make
--local`) and `lua/rank_statistics` (`sh tools/coverage.sh`, which runs
`luarocks install`) write the shared tree from scripts, so they never took
the lock. LuaRocks then refused one of two concurrent writers ("command
'make' requires exclusive write access to /home/runner/.luarocks"), which
failed 11 of 19 scheduled full builds. The spec is B07's addendum.

## Fixed

- `buildResourceKeysForOS` also reads the scripts a BUILD command invokes
  (`internal/executor/script_locks.go`) and applies `luarocksTreeWriteRe` to
  their text. It recognises `sh`/`bash`/`dash`/`ksh`/`zsh <script>`,
  `source`/`.`, `./x` and `*.sh|.bash|.cmd|.bat|.ps1` command words, cmd's
  `call` and `cmd /c`, and `powershell`/`pwsh -File`. It follows `cd`, keeps
  a subshell's `cd` inside its parentheses, and keeps quoted text as one
  word.
- This also closes the same gap on Windows for `lua/conduit` and
  `lua/tcp_client`, whose `BUILD_windows` runs a PowerShell script that runs
  `luarocks install luasocket`.

## Security and bounds

- A script is read only from inside the package. Absolute paths, drive
  letters, escaping `..` and shell expansions are refused without touching
  the filesystem. The file is opened through an `os.Root` for the package,
  which refuses symlinks out of it anywhere along the path, with no
  check-then-open gap; on Unix the open carries `O_NONBLOCK`, so a FIFO
  swapped in at the last moment cannot block a build goroutine. Every
  other check (regular file, at most 1 MiB, capped read) is made on the
  open handle.
- Leading assignments, redirections (`>log`, `2>&1`) and prefix commands
  (`env`, `timeout 600`, `nice -n 5`, ...) are skipped; `pwsh` also runs a
  positional script or a `-Command` string; bare `call NAME` finds
  `NAME.cmd`/`NAME.bat`.
- Lua packages get a word sweep: any word (or `=value`) that names a
  script-like file in the package (script extension or executable bit)
  takes the lock unread, so an unrecognised invocation form is not skipped
  silently. An unterminated quote, `-EncodedCommand`, `sh -c`/`cmd /c`
  nesting past 4, or more than 512 words makes the command unresolved.
- A Lua package fails closed: a refused, missing or unreadable script takes
  the lock. Other languages do not fail closed, because 288 non-Lua packages
  invoke out-of-package scripts on Windows and would all be serialized.
  Their in-package scripts are still read.
- Only one level of indirection is followed.
- Measured against the repository, the lock is added to exactly ten
  package/OS pairs, all Lua. No other package's keys change.

## Tests

- `script_locks_test.go`: `lua/microbenchmark`'s exact shape (fails with the
  scan disabled), negative controls, every invocation form, escapes through
  `../`, `cd ..`, absolute paths, variables and symlinks, missing, oversized
  and directory scripts, the non-Lua scope, and the tokenizer.
- The same file: prefixes, redirections, PowerShell forms, `call NAME`, the
  word sweep (with files that contain no `luarocks`) and unreadable
  commands.
- `script_locks_fifo_test.go` (Unix): the open does not block on a FIFO,
  with a control showing the old `os.Open` does; FIFOs inside the package and behind an
  escaping symlink are never opened.
