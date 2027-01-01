## Unreleased — the error-flag clear mask is tested on the host again

- The mask the board writes back to clear a line error is
  `status_without_errors`, and the fault test checks it for every status.
