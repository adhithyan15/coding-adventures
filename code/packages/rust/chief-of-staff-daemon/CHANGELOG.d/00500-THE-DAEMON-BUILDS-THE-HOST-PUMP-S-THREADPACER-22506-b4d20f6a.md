# Changelog

## Unreleased

- The daemon builds the process supervisor's `ThreadPacer` beside its system
  clock and injects it (#22506), so a host sending frames faster than its
  budget is throttled.
