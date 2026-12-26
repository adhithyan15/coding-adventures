## 2026-12-26: sharper CWE-426 and CWE-78 tests

- The environment test checks `cmd`'s own values (not only names) on Windows,
  compares names exactly on unix, runs `cmd /D /C set`, and requires one of the
  shell's own lines so that empty output cannot pass.
- The bare-name bait is unix only: on Windows the script could never have run.
- The shell-syntax test also looks for `injected` in the directory the child
  would really have written it to.
- The bare-name check also asks for `true`, which the default search path
  finds even with an empty environment. The bait alone stayed green with the
  absolute-path check removed.
