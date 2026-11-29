## [0.01] - Win32 alarm query portability

### Fixed

- `Time::HiRes::alarm` is not implemented by the Windows Strawberry runtime, so the fuzz
  executor uses its rounded-up `CORE::alarm` fallback there. Win32 `CORE::alarm` can arm and
  cancel a timer but always returns zero, which cannot describe a caller's remaining timer.
  The isolation test now selects the available alarm function, uses whole-second deadlines
  for fallback tests, and skips only outer-deadline assertions that depend on querying the
  remaining interval. Cancellation, re-arming, overrun, and the executor's own deadline
  checks remain tested on both paths.
