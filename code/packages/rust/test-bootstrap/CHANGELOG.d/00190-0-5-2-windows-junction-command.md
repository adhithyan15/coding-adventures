## 0.5.2

- The Windows junction regression test uses a fixed `cmd.exe` command tail and typed path environment values, reports command diagnostics, and asserts that `mklink` created a reparse point. Its scratch path exercises spaces and shell metacharacters.
