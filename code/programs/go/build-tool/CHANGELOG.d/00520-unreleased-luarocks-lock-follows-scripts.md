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
  letters, escaping `..`, shell expansions and symlinks whose real target is
  outside the package are refused without reading. Non-regular files (FIFOs,
  devices, directories) and files over 1 MiB are refused without opening.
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
- `script_locks_fifo_test.go` (Unix): FIFOs inside the package and behind an
  escaping symlink are never opened.
