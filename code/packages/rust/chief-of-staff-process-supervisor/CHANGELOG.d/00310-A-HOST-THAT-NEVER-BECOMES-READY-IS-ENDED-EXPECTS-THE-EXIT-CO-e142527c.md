- `a_host_that_never_becomes_ready_is_ended` expects the exit code a kill
  leaves on each platform: none on Unix (a signal), 1 on Windows
  (`Child::kill` is `TerminateProcess(handle, 1)`). It failed the first
  time this crate's tests ran on windows-2025.
