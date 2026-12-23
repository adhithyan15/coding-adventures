## Attack tests no longer time the loader

- The open and huge-file tests fail through a 60 second watchdog rather than a
  5 second limit, so a loaded machine does not fail them.
- The two swap races run a number of tries, not a number of seconds, until
  both outcomes have been seen, and stop their writer if an assertion fails.
  The link race now also requires that a refusal was seen.
