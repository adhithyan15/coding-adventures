### [Unreleased] Entry-detection follow-ups (#23736)

#### Fixed

- `tsx src/cp.jsx ...` loads `cp.ts`; `isEntry` now recognises that name too,
  so a tool started that way no longer exits 0 without running. A real `.jsx`
  file of that name is still a different program.
- `basename`, `cat`, `rm`, `pwd` and the other tools that ran when merely
  imported now run only when they are the program.

#### Changed

- Every tool exports `run`; all but the five file tools take a `ToolHost`
  (command line, terminal, standard input, environment, working directory,
  timers, exit), so they can be run in-process with a fake. File and subprocess
  calls still go to `node:fs` and `node:child_process` directly.
- Helpers that reached for `process` now take what they need:
  `getLoginName(env)`, `getEffectiveUsername(env)`, `getTtyInfo(stdin)`,
  `getUserInfo(host)`, `verifyChecksums(..., io)` and `XargsOptions.warn`.

#### Tests

- The line-by-line guard pattern in `tests/entry.test.ts` is replaced by a check
  of each tool's syntax tree (`tests/entry-check.ts`), with cases it must
  reject.
  It fails on a file that does not parse, and on load-time member reads,
  computed names, shadowed helper names and re-exports.
- `tests/tool-run.test.ts` runs every `ToolHost` tool in-process.
