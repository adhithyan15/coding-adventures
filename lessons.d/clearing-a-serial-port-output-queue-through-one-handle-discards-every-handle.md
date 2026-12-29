---
category: Rust
---

# Clearing a serial port output queue through one handle discards every handle's bytes

The first version of `board-vm-serial`'s bounded port drained, then called
`tcflush(TCOFLUSH)`, in every handle's `Drop`. A `try_clone` handle shares the
device's one output queue, so dropping a clone with a zero timeout threw away
600 bytes that the primary's `write_all` had already reported as written.

A handle's `Drop` may destroy only state that handle owns. For device-wide
state, count the handles (`Arc::into_inner` picks exactly one last dropper),
and do not let an I/O timeout of zero double as the time allowed before data is
destroyed: give the drop wait its own floor and cap.
