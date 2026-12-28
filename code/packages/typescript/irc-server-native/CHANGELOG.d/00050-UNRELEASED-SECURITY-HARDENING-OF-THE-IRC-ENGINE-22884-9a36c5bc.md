## [Unreleased] — Security hardening of the IRC engine (#22884)

### Security

- The native addon caps the MOTD at 1000 strings, rejects non-string lines, and
  rejects a `port` or `maxConnections` that is not an integer in range instead
  of converting it (`NaN` became port 0).
- `tests/engine-guard.test.ts` checks the engine's guards from JavaScript. It runs on test-bootstrap, as part of `npm test`.
