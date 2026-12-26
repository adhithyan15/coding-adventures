- **Fixed (tests):** the socket test helpers now retry a `read` that returns
  `Interrupted` (EINTR) instead of failing with "Interrupted system call". No
  signal handler is needed to cause it: on Linux a socket with a read timeout is
  not restarted after the process is stopped and continued. Every raw `read` in
  the tests goes through `read_retrying`, which is covered with a scripted
  reader. The crate's production code already retried.
