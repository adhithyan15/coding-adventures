---
category: Cross-platform & Windows BUILD_windows
---

# A shell waiting on a FIFO must open it with <> or it can outlive the program

**What went wrong.** A watchdog ran `cat < fifo &` and `echo x > fifo &` to unblock a client. If the client had already closed or removed the FIFO, the background shell stayed blocked in `open` for ever, listed under its parent's command line. It showed only under load.

**The fix.** Open with `<>`, which does not wait for the other end: `exec 4<> "$fifo"`.

**What to do differently.** Have tests assert that no process is left, and re-read a negative control's failure lines: two controls "failed" on this leak rather than on the mutation.
