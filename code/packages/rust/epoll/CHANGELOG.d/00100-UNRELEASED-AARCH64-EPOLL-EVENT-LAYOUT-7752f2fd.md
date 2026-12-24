## Unreleased — aarch64 epoll_event layout

### Fixed

- `struct epoll_event` was declared packed on every architecture. Only x86-64
  packs it; on aarch64 the kernel wrote 16 bytes per event into 12-byte slots
  (heap overflow) and read the token from the wrong offset. The layout is now
  per architecture, with a compile-time size and offset assertion so that a
  cross build fails if it is ever wrong again.
