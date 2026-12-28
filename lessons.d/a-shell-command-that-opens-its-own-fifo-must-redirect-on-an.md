---
category: Cross-platform & Windows BUILD_windows
---

# A shell command that opens its own FIFO must redirect on an earlier line, or a parse error hangs the reader

**What went wrong.** The Lua `board_vm_session` adapter first ran `program args > fifo; exec cat >/dev/null` and then blocked in `io.open(fifo)`. A negative control that broke argument quoting made `sh` reject the whole line, so the redirect never happened and the test hung instead of failing.

**The fix.** Put `exec > fifo` on its own first line. `sh` runs one line before parsing the next, so any later failure is seen by the reader as end of file.

**What to do differently.** When a reader waits for a FIFO writer, make opening the writer the first thing that can happen, and give negative controls a timeout.
