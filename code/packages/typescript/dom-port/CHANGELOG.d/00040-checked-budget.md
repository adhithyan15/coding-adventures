## Unreleased

- Security (CWE-1284, CWE-770): `createRecordingDom` used the caller's budget
  object as it was. A partial object, a `NaN` or a later write switched limits
  off. It now requires every limit as an own positive safe integer, refuses
  unknown keys, and keeps a frozen copy. `attenuateBudget` checks its base the
  same way. `maxLog` must be a safe integer of 0 or more.
