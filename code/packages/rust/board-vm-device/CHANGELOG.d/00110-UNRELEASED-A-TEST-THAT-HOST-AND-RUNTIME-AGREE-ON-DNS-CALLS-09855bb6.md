## Unreleased — a test that host and runtime agree on DNS calls

- Test only: `tests/dns_wait_agreement.rs`. For every attempt count, both
  retrying DNS capabilities and about 330 backoffs around every point where
  the answer can change, the host writer accepts the call exactly when the
  runtime runs it. When the host refuses, the test builds the bytes an
  unchecked host would have sent and requires the runtime to refuse them
  with no board call. Accepted calls run on a board whose resolver never
  answers and must use every exchange, sleep exactly the predicted total,
  and stay within 8 exchanges and 65,535 ms.
