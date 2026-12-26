## Unreleased

### Security

- Hardening (CWE-789): deserialiseTokens clamps the untrusted header count to the complete tokens present instead of looping over the claimed count (no preallocation existed, so not a crash, but iteration no longer depends on the claim). decode stops at an invalid (zero or too-large) offset instead of pushing undefined bytes.
- Added tests/hostile_headers.test.ts (wired into the npm test scripts): hostile headers checked for bounded time, plus round trips over every byte string of length <= 2 and a seeded random sample.
