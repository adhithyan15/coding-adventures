- Test scratch package directories are named with a per-process counter, not only the
  clock (#22533): parallel tests can read the same nanoseconds on macOS and
  Windows, so process id and time alone could name one path twice.
  `package.rs` also makes each with `create_dir`, and a test takes 1,000
  names back to back and requires them all distinct.
