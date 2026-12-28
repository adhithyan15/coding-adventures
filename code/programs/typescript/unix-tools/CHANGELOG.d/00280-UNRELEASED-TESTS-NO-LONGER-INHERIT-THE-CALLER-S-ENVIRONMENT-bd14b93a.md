### [Unreleased] tests no longer inherit the caller's environment (#24045)

#### Fixed

- Tests that start a real program gave it the caller's environment. Since
  #24028 one stray non-UTF-8 variable in a shell or CI runner failed dozens of
  them. Every test now starts processes through `tests/real-cli.ts`, with a
  fixed `PATH`, `HOME`, `LC_ALL` and `TZ`, plus only what the case passes.
- The in-process `df` tests ran whatever `df` was on the runner's `PATH`; with
  a broken one, some passed by checking an empty list. They now use a fake.

#### Changed

- `getFilesystemInfo` takes the df to run as a required argument. The system's
  df is chosen only by `run`.
