# Release a signalled root handle before Windows Job accounting

The D174 supervisor can observe that the root process has exited while the
Windows Job still reports an active process. Windows accounting may not reach
zero while the supervisor retains its own signalled process handle. During an
already-refused forced teardown, cache the root's actual exit status, release
only that owned root handle, then use the existing bounded Job accounting
check. Keep the Job and pipe readers open, preserve the original deadlines and
still require an observed zero active-process count before cleanup is credited.

Handle release and pipe EOF do not prove that descendants are gone. A release
error remains a cleanup refusal, and later accounting zero cannot revoke an
earlier sticky refusal. Do not add another query, wait, retry, or termination
call to make the accounting appear clean. The historical `TotalProcesses=2,
ActiveProcesses=1` result did not identify which member was represented by the
active count, so this ordering fix must not be described as its proven cause.
---
category: Cross-platform & Windows BUILD_windows
---
