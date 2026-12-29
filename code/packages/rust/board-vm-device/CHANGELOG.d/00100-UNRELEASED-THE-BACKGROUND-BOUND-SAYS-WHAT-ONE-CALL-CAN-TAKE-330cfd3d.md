## Unreleased — the background bound says what one call can take

- Documentation only. `DEFAULT_BACKGROUND_INSTRUCTION_SLICE` and the README
  said a background slice is away from the transport for at most one
  waiting call and gave 65.535 seconds as the longest. That was wrong while
  the retrying DNS calls could sleep for hours inside one call. The runtime
  now caps a call's sleeping at 65.535 seconds, and the text states the
  bound as it is: `65.535 s + 32 * T` plus one program length of dispatch,
  `T` being the longest a single HAL call of the board may block, and
  unbounded if the HAL has no timeouts.
