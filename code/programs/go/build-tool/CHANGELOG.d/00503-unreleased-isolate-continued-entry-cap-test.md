## Unreleased — Isolate the oversized Cargo continuation regression

- The 1 MiB continued-entry timing test now resolves a small synthetic package
  world rooted at a fake Git marker and checks the exact manifest path, line,
  and entry-size refusal. This keeps the existing one-second bound on the
  full resolver call while ensuring a generic refusal cannot satisfy the test.
