---
category: Security boundaries
---

# Keep a trusted namespace init when native tools can reset parent-death signals

The stronger ready/release timeout probe still failed on PR #20917's hosted
runner: the descendant wrote after timeout handling had returned. Local
success, even with the same Bubblewrap binary, did not prove the hosted
process-lifetime behavior. The exact hosted exec/privilege-policy cause remains
unconfirmed; a native process can also explicitly clear its own parent-death
signal, so the boundary must not depend on that signal remaining set in native
code.

Keep Bubblewrap's trusted C namespace init and put adoption/reaping in a
single-purpose supervisor process. Preserve finite execution and cleanup
budgets, fail closed on supervisor errors, and never change the importing
caller's subreaper state. Verify ordinary exit, timeout, explicit parent-death
signal reset, and cancellation with real owned processes before publishing.
