- Tests for brokers that never become ready (#22645), with two new fixtures,
  `broker-e2e-silent-broker` and `broker-e2e-exiting-broker`: `start` does
  not hold the supervisor's lock, the failure is a launch failure, and stop,
  drop and each failure leave no process. The wrong-key test now observes
  the refusal through `inspect`.
