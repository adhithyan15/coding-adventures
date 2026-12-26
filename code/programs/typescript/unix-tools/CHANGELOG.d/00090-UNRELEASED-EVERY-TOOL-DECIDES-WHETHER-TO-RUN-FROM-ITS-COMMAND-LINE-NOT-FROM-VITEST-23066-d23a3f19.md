### [Unreleased] Every tool decides whether to run from its command line, not from VITEST (#23066)

#### Fixed

- `tar`, `cmp`, `comm`, `cut`, `df`, `diff`, `du`, `env`, `grep`, `groups`,
  `id`, `join`, `logname`, `ls`, `md5sum`, `nproc`, `paste`, `sha256sum`,
  `sleep`, `sort`, `tty`, `uname`, `whoami`, `xargs` and `yes` no longer do
  nothing and exit 0 when `VITEST` is set in their environment (CWE-489). They
  use the same `isEntry` check as `cp`, `mv`, `chmod`, `chown` and `split`.
- `tsx src/cp.js ...` loads `cp.ts`; `isEntry` now recognises that name, so
  no guarded tool (the five file tools included) exits 0 without running.
- Importing one of these modules now runs `main` in no environment.

#### Added

- `tests/entry.test.ts` starts every tool with `VITEST=1` and `NODE_ENV=test`,
  checks that guarded tools are mute when only imported, and that no source
  reads a test variable.
