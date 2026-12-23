---
category: Supply chain & CI pinning
---

# An npm audit gate turns red when an advisory is published, with no change to the repository

**What went wrong.** Venture's `scripts/build-all.sh` and `build-all.ps1` run
`npx --yes npm@11.19.1 audit --audit-level=high` in the generated html and
webcomponent projects, whose `package.json` is copied from
`code/programs/mosaic/venture-browser/host/web/package.json`. Then
GHSA-wp8c-jm64-5g84 (parse5 7.0.0 - 8.1.0, high) was published (first seen
failing CI on 2026-12-22). That `package.json` pinned `jsdom` 25.0.1, which
depends on `parse5 ^7.1.2`, so the audit failed. It broke the Venture Windows
backend matrix on unrelated PRs (and probably the daily full build), though
nobody had changed the package. An audit reads a live advisory database, so
its verdict on a fixed dependency tree can change from one day to the next.

**Fix.** Bump the direct dependency to the oldest release whose *declared*
range excludes every vulnerable version. List the candidates with
`npm view jsdom@<v> dependencies.parse5`. jsdom 27.0.1 to 31.0.1 declare
`^8.0.0` or `^8.1.0`: today a fresh install resolves those to 8.1.1, but they
still admit 8.0.x and 8.1.0. `host/web` has no lockfile, so only the declared
range constrains what a future install gets. jsdom 31.1.0 is the first to
declare `^8.1.1`, and the fix pins it. Then check the new release's
`engines.node` against the Node version CI installs (`node-version` in
`.github/workflows/ci.yml`, 22.23.5 here) and copy the range into the
package's `engines`. Finally, emit the project, install, test and audit
exactly as the build script does.

**Next time.**

- When an audit step fails on a branch that does not touch its package, run
  the same audit against `origin/main` first. If main fails too, the cause is
  a new advisory, not the branch. Fix it in its own small PR. Never lower
  `--audit-level`, add `--omit=dev`, or drop the step to get past it.
- `npm audit fix --force` suggests the newest major (jsdom 31.3.0 here). Pick
  the lowest version that fixes the advisory, so the dependency change and any
  `engines` change are as small as they can be.
- A tree that no audit step gates can hold the same vulnerable package
  without any CI failure. When the gated package is fixed, list the others
  that hold it: here 31 committed `package-lock.json` files still resolve
  parse5 7.3.0, mostly through jsdom.
