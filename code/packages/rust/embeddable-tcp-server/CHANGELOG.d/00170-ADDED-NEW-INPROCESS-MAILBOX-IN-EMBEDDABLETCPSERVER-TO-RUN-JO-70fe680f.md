- Added `new_inprocess_mailbox` in `EmbeddableTcpServer` to run job execution in
  `generic-job-runtime`'s `RustThreadPool` while keeping the TCP callback and
  mailbox return path unchanged.
