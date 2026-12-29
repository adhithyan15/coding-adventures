## Unreleased — a background slice ends when a sleep returns

- Test expectation only; this crate's own code is unchanged. The runtime
  now also checks its budget when a capability call that may have waited
  returns (BVM03, "Instruction Budget"), so a background `RUN` of blink does
  the setup and the first half of the blink (configure, write high, sleep)
  in its own slice, and the second half (write low, sleep) on the next
  `poll_background`. `host_can_upload_and_run_blink_through_uno_r4_device`
  checks both slices; it used to expect the whole lap from the `RUN`.
