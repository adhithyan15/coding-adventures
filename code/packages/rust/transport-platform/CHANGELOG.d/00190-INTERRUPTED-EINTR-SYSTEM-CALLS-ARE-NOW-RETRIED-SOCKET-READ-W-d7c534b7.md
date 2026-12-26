- Interrupted (EINTR) system calls are now retried: socket `read`, `write` and
  `write_vectored` in the epoll and kqueue providers, and the `eventfd` /
  `timerfd` counter reads and writes on Linux, including the one behind
  `WakeHandle`. `WouldBlock` is handled as before.
