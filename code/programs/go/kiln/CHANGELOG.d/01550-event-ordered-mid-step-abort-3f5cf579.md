# Event-ordered mid-step abort fixture

Replace the 700 ms startup timer with the existing confirmed-record/FIFO
completion protocol. The harness closes the listener before releasing the
confirmed probe to attempt its next exec, whose raw ENOSYS result is asserted.
The early-handover descriptor regression remains separate. Adds a host-side
probe test for a post-release exec failure without namespaces.
