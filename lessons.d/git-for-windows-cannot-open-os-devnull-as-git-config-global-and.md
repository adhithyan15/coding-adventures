---
category: Cross-platform & Windows BUILD_windows
---

# Git for Windows cannot open os.devNull as GIT_CONFIG_GLOBAL and ignores a hook's executable bit

All seven tests that ran a generated publish script passed on Linux and failed
on windows-2025 at their first `git` call: Node's `os.devNull` is `\\.\nul` there,
which Git for Windows cannot open. Point `GIT_CONFIG_GLOBAL` at an empty file.

The same tests also leaned on other POSIX behaviour. Disable a hook by removing
it, not by `chmod`. Put a stand-in command on `PATH` inside bash, because Git
for Windows' `bash.exe` prepends its own directories, and assert the stand-in
really ran so that the test cannot pass without it.
