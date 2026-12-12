---
category: TypeScript / JavaScript
---

# A lockfile written by local npm 10 can fail npm ci under CI's npm 11, and npm ci --silent hides why

**What went wrong.** `code/sites/products` failed in CI on Linux (2.7 s) and Windows (4.6 s) with **no output at all**, and passed locally. The cause: CI installs `npm@11.13.0`, while the local machine had npm 10.9.9. npm 10 wrote a `package-lock.json` that records esbuild 0.28.2's optional platform dependencies but no `node_modules/@esbuild/<platform>` entries. npm 11's `npm ci` refuses that lockfile (`EUSAGE … Missing: @esbuild/aix-ppc64@0.28.2 from lock file`). The BUILD ran `npm ci --silent`, which suppresses even the error, so the build tool had nothing to print.

**Fix.** Regenerate the lockfile with CI's npm (`npx -y npm@11.13.0 install --package-lock-only --ignore-scripts`). Confirm `npx -y npm@11.13.0 ci` succeeds and `code/scripts/npm_lockfiles.py` passes. Drop `--silent` from the BUILD so a future install failure is visible (`npm ci --no-audit --no-fund` keeps the log quiet without hiding errors).

**Do differently.** Generate and verify lockfiles with the npm version CI pins (see the `npm install --global npm@…` step in `.github/workflows/ci.yml`), not whatever npm the machine has. Never pass `--silent` to a command whose failure you need to diagnose from CI logs.
