### Build and deploy wiring

- `code/sites/data/portfolio-stats.json` is read from outside the package
  root, so it is now a declared repository input of `unknown/landing-page` in
  the build tool's `repositoryInputConsumers` table, and `code/sites/data/**`
  is in the `paths` filters of `deploy-root.yml`. A stats refresh alone
  schedules and redeploys the page.

