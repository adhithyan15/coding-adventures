- **Cross-thread reactor wakeup.** Each reactor registers a wakeup at construction
  and hands its `StreamMailbox` a `WakeHandle`; `StreamMailbox::push` fires it
  after enqueuing, so an off-reactor write interrupts `poll` and flushes in
  milliseconds instead of waiting out the poll timeout (default 10 ms). Best-effort
  and non-fatal: on platforms whose wakeup can't be shared across threads, the
  mailbox simply has no handle and the reactor drains on its next poll as before.
