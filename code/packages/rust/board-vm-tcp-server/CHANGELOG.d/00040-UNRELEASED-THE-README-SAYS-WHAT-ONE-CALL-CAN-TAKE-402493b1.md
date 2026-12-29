## Unreleased — the README says what one call can take

- Documentation only: one capability call sleeps at most 65.535 seconds
  (the runtime now refuses retrying DNS calls whose total backoff is more),
  and what else it waits for belongs to the HAL.
