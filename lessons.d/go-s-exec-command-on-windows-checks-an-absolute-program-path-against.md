---
category: Cross-platform & Windows BUILD_windows
---

# Go's exec.Command on Windows checks an absolute program path against PATHEXT at construction, so a test path that does not exist sets cmd.Err

PR #22381's `TestCommandRunsTheGivenProgram` passed on Linux and macOS
but failed on `windows-2025`. It built a `Git` around an absolute path that
was never created (`<tmp>/bin/git`) and asserted `cmd.Err == nil`.

On Windows, `exec.Command` / `exec.CommandContext` run `lookExtensions` on an
absolute name as soon as the command is constructed (`os/exec/exec.go`). That
check confirms the file exists, or adds a PATHEXT extension. A missing file
sets `cmd.Err` before anything runs. On other platforms the lookup waits
until `Start`.

**Fix:** a test that inspects a constructed `*exec.Cmd` should point it at a
file that exists. On Windows that file must be named with an extension it
expects, such as `git.exe`. Production code that hands `exec` a resolved,
existing `.exe` is unaffected.

**Do differently:** when a Go test asserts on `cmd.Err` or `cmd.Path` for an
absolute program, make the program real. Name it per `runtime.GOOS`, and
remember that Linux CI alone will not catch this.
