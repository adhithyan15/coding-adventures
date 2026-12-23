### Input generation: the one-read test is exact

- The test now asks for the line to be read exactly once, so a line search
  that stops being counted fails it too. `first_stop` says that a stop
  comparison is charged after it runs.
