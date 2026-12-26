- A torn step loses what it cancelled, so nothing queued before it is now
  performed until the machine has reacted (EM-P17): a torn timer step is given a
  timer again, and a torn command is reported `Lapsed::CommandLost` (new
  variant; breaking for exhaustive matches). The command is still not replayed.
- `Outbox::recover` is public, so a caller can cancel by hand after an unwind.
- `tests/no_test_hooks.rs` sees spaced or commented attribute and macro forms,
  scans comment-like lines that hold a quote, and checks dependency values.
