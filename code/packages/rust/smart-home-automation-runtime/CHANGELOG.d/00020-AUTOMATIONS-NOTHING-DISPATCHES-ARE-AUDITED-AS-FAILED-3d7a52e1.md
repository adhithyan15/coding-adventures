- An automation command that nothing dispatches no longer counts as executed
  or writes optimistic state (issue 22674). Without an injected
  `with_command_dispatcher`, the run is audited as `Failed` with the stable
  `NOT_DISPATCHED_MESSAGE` and its trigger is still consumed. No new persisted
  outcome variant was added, so older binaries can restore the snapshot.
