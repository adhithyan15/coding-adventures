- Blocking CI wiring: `deploy-products.yml`, `deploy-blog.yml` and `deploy-root.yml`
  run `npm run quality:responsive` against each built site (pinned Chrome for
  Testing 154.0.8037.92) before the deploy plan and upload the JSON report as
  `pf02a-responsive-report-<site>`.
