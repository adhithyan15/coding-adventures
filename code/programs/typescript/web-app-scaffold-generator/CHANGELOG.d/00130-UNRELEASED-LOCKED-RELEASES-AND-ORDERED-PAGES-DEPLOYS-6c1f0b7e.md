## Unreleased

- Security: the generated Electron release workflow installs with
  `npm ci --ignore-scripts`, so it needs committed `package-lock.json` files for
  the wrapper and the renderer app. The wrapper's README says how to make them.
- The generated Pages workflow takes the shared `gh-pages-deployment` group at
  workflow level, covering the build as well as the publish, so a slow older
  build cannot publish after a newer one. Workflows generated earlier are not
  rewritten.
