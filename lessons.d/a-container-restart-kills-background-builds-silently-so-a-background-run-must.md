---
category: Repo policy / workflow reminders
---

# A container restart kills background builds silently, so a background run must end with a sentinel line that is checked before its result counts

In the cloud sessions this repo is worked from, the container can be restarted
underneath a running session (dmesg then shows a fresh boot).  Every process
started in the background is killed with it, and nothing reports the death: the
output file simply stops part-way.  During the W2 slice 8 merge (#21644) a
BUILD verification run for warrant-grammar, vos-link and vos-model-sat died
this way; its log showed only passing lines, which read like a healthy run that
was still going.

### What to do instead

- End every background verification script with a sentinel line
  (for example `echo ALLDONE`) after a per-package summary
  (`== <pkg>: N lines, F failed`).
- Count the result only if the sentinel is present and every summary says
  `0 failed`; a log without the sentinel means "did not finish", not "passed".
- Start long runs through the session's own background-task mechanism, which
  notifies on exit, rather than a bare `nohup ... &`, so a death is noticed when
  the notification never arrives or reports an unexpected exit.
- After a suspected restart, check `dmesg | head` or the uptime before trusting
  any background output, and re-run.
