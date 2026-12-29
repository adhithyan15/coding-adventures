## Unreleased: the noisy-line test waits for the noise

### Fixed

- A test of the quiet close failed now and then: it slept half a second for
  its noise process to start, and on a busy machine that was not enough. It
  now waits for the first line.
- The noise no longer pauses on a timer, and the control has three tries: a
  gap of 50 ms on a busy machine counted as quiet.
