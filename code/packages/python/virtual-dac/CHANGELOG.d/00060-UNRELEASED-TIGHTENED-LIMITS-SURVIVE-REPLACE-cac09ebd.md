## Unreleased — tightened limits survive replace

### Changed

- `ZeroOrderHoldDACSignal` stores its two limits (outside repr and equality), so `dataclasses.replace()` keeps them.

