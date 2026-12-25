- `TransportPlatform::adopt_stream(fd)` — adopt an already-connected socket
  (owned `AdoptableFd`: `OwnedFd` on Unix, `OwnedSocket` on Windows) as a managed
  stream, returning its `StreamId`. This is the receiving half of an **accept
  fan-out**: a single acceptor accepts on one listener (needed where
  `SO_REUSEPORT` doesn't load-balance, e.g. macOS/BSD) and hands each accepted
  socket to a worker platform on another thread, which adopts it and then drives
  it like any other stream (`configure_stream` + `set_stream_interest`, exactly as
  after `accept`). Implemented for the kqueue and epoll backends; the default
  returns `Unsupported` (Windows/IOCP), so the trait stays cross-platform.
