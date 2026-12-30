## An aborted shrink is not called minimal

### Fixed

- `minimal=` now means the shrinker stopped by itself. A shrinker that panicked (for example because
  the property panics on a smaller input) or returned a passing value gives `best=` and says
  shrinking aborted.
