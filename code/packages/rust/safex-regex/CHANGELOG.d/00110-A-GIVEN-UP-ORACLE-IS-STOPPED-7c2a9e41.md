## A given-up oracle is stopped

- `tests/redos_node.rs` no longer leaves a process running when it gives up.
  The twentieth timeout panics after a replacement oracle has started, and
  nothing stopped it: its `sleep 30` kept the test run's output open, so the
  build tool failed the package although every test passed. The worker now
  stops its process when dropped, and a test checks that giving up leaves
  none running.
