## Unreleased — test listener removal with a recording token, not spies

### Changed

- The listener-cleanup test passes a cancellation token whose signal records `add`/`removeEventListener`, and the test helper no longer defines `spyOn` (CI-S16, #22857). No production change.

