---
category: CI & GitHub Actions
---

# `npm run bootstrap` is an install, so a job with a write token needs the locked, script-free form

The blog, root and products deploy jobs held `contents: write` and ran
`npm run bootstrap`, which is `npm install --package-lock=false` over the whole
`file:` graph with install scripts on. A guard that looked for `npm ci` and
`npm install` in workflow text passed, because the install was inside a script.

`--frozen` alone was not a drop-in fix: it also runs every package's `build`,
the site's own included, which the development mode never did. Use
`--frozen --required-builds-only`, and run a changed bootstrap mode from a clean
checkout before trusting it.
