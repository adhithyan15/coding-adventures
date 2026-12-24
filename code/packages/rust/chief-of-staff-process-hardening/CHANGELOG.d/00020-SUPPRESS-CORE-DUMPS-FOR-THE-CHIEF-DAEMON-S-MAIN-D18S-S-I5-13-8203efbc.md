- `suppress_core_dumps()`, for the Chief daemon's `main` (D18S S-I5; #13980
  P2.6a). It applies these measures:
  - every Unix: `RLIMIT_CORE` set to zero, soft and hard, so nothing later
    can raise it;
  - Linux: `prctl(PR_SET_DUMPABLE, 0)`. This also makes `/proc/<pid>`
    root-owned, and refuses ptrace from any process of the same user;
  - macOS: `ptrace(PT_DENY_ATTACH)`.

  Each measure that has a getter is read back, and a mismatch is an error.
  `PT_DENY_ATTACH` has none. On macOS, the report also lists the Hardened
  Runtime without `get-task-allow` as missing. That is what stops
  `task_for_pid` reads, and it is a build-signing setting.
  The returned `CoreDumpProtection` lists what was applied, and what this
  platform still lacks: the BSDs' attach denial, and Windows' process DACL
  (step 8).
