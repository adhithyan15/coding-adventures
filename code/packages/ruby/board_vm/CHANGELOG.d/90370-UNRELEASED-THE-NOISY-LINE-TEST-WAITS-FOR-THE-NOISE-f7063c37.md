## Unreleased: the noisy-line test waits for the noise

### Fixed

- A test of the quiet close failed now and then: it slept half a second for
  its noise process to start, and on a busy machine that was not enough. It
  now waits for the first line.
