- `accept`, `read` and `write` calls that report `PlatformError::Interrupted`
  (EINTR) are now retried. Before, an interrupted read or write closed a healthy
  connection, and an interrupted accept made `serve` return, stopping the event
  loop. Every other error behaves as before. New tests inject a scripted
  platform, so they run on every operating system.
