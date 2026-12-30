- Unreleased — one dead connection is not a listener error
  - Fixed:
    - `accept` returned `InvalidResource` when the client had reset its connection
      before it was accepted (configuring the socket fails with `EINVAL` on macOS),
      which callers take to mean the listener is gone: one client could end a
      server. A connection that cannot be set up is now closed and the next one
      taken (epoll, kqueue and IOCP).
    - `ECONNABORTED` from `accept` now moves on to the next connection instead of
      being returned.
    - IOCP no longer reports a listener error event when a completed accept cannot
      be set up.
