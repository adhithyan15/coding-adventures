---
category: TypeScript / JavaScript
---

# A fresh-checkout build is the only proof a site's dependency graph builds: stale dist/ output hid a missing build step

#21087 added `mermaid-diagram-image` to the products site. Locally,
`npm run bootstrap && npm run build` passed and 2145 pages verified. In CI the
products deploy failed before the first stage: `forme clean` could not load
`forme.config.ts` because
`diagram-layout-graph/dist/index.js` did not exist. That package (like
`diagram-to-paint` and about a hundred others) exports
`"import": "./dist/index.js"`, and Node resolves the `import` condition. The
site's development bootstrap only ran `npm install` in each local dependency,
never `npm run build`, so nothing created `dist/`. The local run passed only
because an earlier package build had left a `dist/` behind.

Fix: `forme-cli/bin/bootstrap.mjs` now also builds a dependency when an
`exports` target points into `./dist/` and it has a `build` script
(`exportsBuiltOutput`). Frozen installs already built every package.

Do this: before claiming a site builds, run `git clean -fdX` over
`code/sites` and `code/packages/typescript` (ignored output only) and run
`npm run build:clean` from that fresh state. CI always starts from a fresh
checkout; a workstation almost never does. When a new dependency enters a
site, check its `exports` for `dist/` targets.
