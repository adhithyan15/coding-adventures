---
category: CI & GitHub Actions
---

# A resource lock derived from BUILD text misses a write inside a script the BUILD runs

The Go build tool takes `global:luarocks-tree` when a BUILD command matches
`luarocksTreeWriteRe`. PR #20111 added `lua/microbenchmark`, whose whole
BUILD is `sh tools/build.sh`, and `lua/rank_statistics`, whose BUILD runs
`sh tools/coverage.sh`. Both scripts write `~/.luarocks` (`luarocks make
--local`, `luarocks install`). Neither BUILD says `luarocks`, so neither took
the lock, and LuaRocks refused whichever writer came second:

    Error: command 'make' requires exclusive write access to
    /home/runner/.luarocks - try --force-lock to overwrite the lock

It failed 11 of 19 scheduled full builds over two weeks, always in a
*different* Lua package (`json_value`, `brainfuck_wasm_compiler`, ...)
from the one that caused it. The progress line gave it away: in 9 of the 10
earlier failures, `lua/microbenchmark` was building at the same time. On
Windows, `lua/conduit` and `lua/tcp_client` had the same gap through
`powershell -File tools\run-tests.ps1`.

This is the earlier lesson
(`a-package-manager-lock-keyed-on-a-list-of-subcommands-misses-the.md`)
one level down. That fix widened the subcommand list. This one widens
*where the tool looks*.

Fix (#22497): two layers.

- `internal/executor/script_locks.go` reads the scripts a BUILD command
  invokes and applies the same regex. It reads only inside the package and
  refuses symlinks out, FIFOs and big files. Lua packages fail closed on a
  script it cannot read. Only one level is followed.
- The two packages set `CA_LUAROCKS_TREE`/`CA_LUAROCKS_COVERAGE_TREE` to
  package-private trees, so they no longer write the shared tree at all.

### Next time

- When a "lock" error names a shared tree, look for the writer that is *not*
  holding the lock, not at the package that failed. Read the progress line
  for who else was building.
- A new package that runs its build through a script hides every write from
  text-based checks. Prefer a private tree (`--tree`, a temp HOME, a
  package-local prefix) over relying on the global lock.
- Before failing closed, measure. Failing closed for every language here
  would have serialized 288 packages that run shared scripts on Windows.
  A census over every BUILD front on every OS put the change at exactly ten
  package/OS pairs.
- Extend the census in the earlier lesson to scripts:
  `git grep -l luarocks -- 'code/**/*.sh' 'code/**/*.cmd' 'code/**/*.ps1'`
  and check that each one's package takes the lock.
