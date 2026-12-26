- Added a thread-safe outbound mailbox so off-reactor worker threads can queue
  writes or close requests by `ConnectionId`.
