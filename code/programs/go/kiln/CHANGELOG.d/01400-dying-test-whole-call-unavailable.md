# The dying-threads test accepts two more whole-call shapes (#22590)

`TestSandboxStraceDyingThreads` failed now and then in CI. strace had
printed a whole `openat` or `newfstatat` ending `= ? <unavailable>` for a
thread that died inside it. The test knew that one-line spelling only for
`getdents64`.

- **Test-only.** The trace parser is unchanged and still refuses these
  lines as `unresumed-call`.
- **What is accepted.** A whole `openat`, `newfstatat` or `getdents64`
  (the reading calls the probe's workers make), and only when the refusal
  is `unresumed-call`, the same pid generation exits later, and that pid
  prints nothing between the line and its exit.
- **Stricter for `getdents64`.** It used to be accepted on an
  `unparsable-line` or `result` refusal too, and with other lines from the
  pid before the exit.
- **Negative controls.** No later exit, another pid's exit, a reused pid,
  and other calls (`read`, `fstat`, `statx`, `openat2`, `write`,
  `execve`) stay unrecognized.
