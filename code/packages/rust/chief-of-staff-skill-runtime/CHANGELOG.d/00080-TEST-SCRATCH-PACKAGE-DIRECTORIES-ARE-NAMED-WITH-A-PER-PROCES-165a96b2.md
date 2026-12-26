- Test scratch package directories are named with a per-process counter, not only the
  clock (#22533): parallel tests can read the same nanoseconds on macOS and
  Windows, so process id and time alone could name one path twice.
