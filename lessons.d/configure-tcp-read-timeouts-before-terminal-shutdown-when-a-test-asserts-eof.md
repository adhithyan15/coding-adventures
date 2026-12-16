---
category: Cross-platform & Windows BUILD_windows
---

# Configure TCP read timeouts before terminal shutdown when a test asserts EOF

The macOS job for PR #21661 failed three lifecycle tests at `TcpStream::set_read_timeout` with `EINVAL` after the client had shut down its write half and the server had observed EOF. The corresponding Linux tests passed. The tests were changing a socket option after the connection had entered its terminal state.

**Fix:** configure the bounded read timeout while the socket is active. When a response-drain helper temporarily uses a shorter timeout, restore the bounded timeout before half-closing the client. Keep the exact `read()` error propagation and assert that EOF returns zero bytes; do not catch `EINVAL` or weaken the EOF oracle.

**Rule:** set socket options before shutdown or close. Keep bounded reads after shutdown only for the expected protocol result, such as observing EOF.
