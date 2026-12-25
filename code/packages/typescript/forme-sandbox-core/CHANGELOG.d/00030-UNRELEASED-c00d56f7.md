## Unreleased

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.
- Declare the native launcher as `proc:exec`, the capability that starting a
  program needs. The manifest said `proc:spawn`, which was never a Spec 13
  pair. It went unnoticed while `spawn` was an unknown action, but D21 now
  defines `spawn` for `thread` (starting a worker inside the process), so
  `proc:spawn` became a rejected cross-pair.

