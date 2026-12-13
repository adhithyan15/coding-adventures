---
category: Cross-platform & Windows BUILD_windows
---

# Use supervisor-owned ConPTY instead of DETACHED_PROCESS for Windows Job trees

When a supervised Windows root process is launched with `DETACHED_PROCESS`, it
starts with no console handle. Any console-subsystem child it spawns with
default creation flags (such as a `rustup` proxy invoking `cargo.exe`, or
`cargo` invoking `rustc.exe` and test binaries) causes Windows to allocate a
new `conhost.exe` inside the child's private Job object. That `conhost.exe`
tears down asynchronously after the root exits, causing fail-closed Job
accounting to observe `total=3, active=1` and refuse the command. Using
`CREATE_NO_WINDOW` still places a headless `conhost.exe` inside the child Job,
and dropping console detachment shares the supervisor's live console.

Have the supervisor create an isolated ConPTY pseudo-console via
`CreatePseudoConsole` (with a non-inheritable input pipe kept open until
teardown and `\\.\NUL` output) before launching the root, pass it through
`PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`, and drop `DETACHED_PROCESS` and
`CREATE_NO_WINDOW`. Descendants inherit the supervisor-owned ConPTY without
spawning `conhost.exe` inside the child Job, raw stdio pipes remain byte-exact,
and `_WindowsJobCompletion` requires no relaxation.
