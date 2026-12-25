## Unreleased

- Declare the native launcher as `proc:exec`, the capability that starting a
  program needs. The manifest said `proc:spawn`, which was never a Spec 13
  pair. It went unnoticed while `spawn` was an unknown action, but D21 now
  defines `spawn` for `thread` (starting a worker inside the process), so
  `proc:spawn` became a rejected cross-pair.

