## Unreleased

- The fan-out acceptor no longer stops for good on the first accept error.
  A peer that connects and resets before the accept (ECONNABORTED /
  WSAECONNRESET), or a passing descriptor/buffer shortage, used to end the
  acceptor thread and leave the runtime silently refusing everyone. Those
  errors are now skipped (with a short back-off for shortages); only `stop`
  ends the loop. Fan-out worker listeners use a backlog of 1.
- Multi-worker runtimes on Windows use the accept fan-out (one listener,
  accepted sockets round-robined to the workers and adopted by their IOCP
  providers) instead of `SO_REUSEPORT`, which Windows does not have and the
  Windows provider refuses. `bind_windows_sharded` with more than one worker
  used to fail at bind; `sharded-echo-bench`'s two multi-shard tests failed
  that way. New Windows test that connections spread across shards.
- Keep the BSD-only accept fan-out state clean under Rust 1.97 when compiling
  the Windows transport dependency closure.

