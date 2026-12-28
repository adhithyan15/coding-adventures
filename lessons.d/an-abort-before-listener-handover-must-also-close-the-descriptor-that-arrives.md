---
category: Testing & coverage
---

# An abort before listener handover must also close the descriptor that arrives later

The Kiln supervisor's `Abort` set an atomic flag and closed the current listener.
When startup took longer than the test's 700 ms timer, there was no listener yet.
The receiver later published the handed-over descriptor, saw the abort flag and
stopped, but left that descriptor open. The real initial exec could wait until
the outer 60-second deadline. Its CI log showed zero notifications and no output.

A namespace-free regression sent a pipe writer through the real descriptor
hand-over. Before the fix, the receiver stopped but reading the pipe timed out;
after the fix, it reached EOF before `Finish`. Re-checking abort after publishing
the listener closes the late descriptor while the ordinary `Abort` path covers
the opposite ordering. The unclean result remains unchanged.

When testing cancellation across resource acquisition, check a resource-lifetime
observation (EOF here), not only a stopped task or a cancellation status. Keep
real-kernel integration coverage separate from the descriptor regression.
