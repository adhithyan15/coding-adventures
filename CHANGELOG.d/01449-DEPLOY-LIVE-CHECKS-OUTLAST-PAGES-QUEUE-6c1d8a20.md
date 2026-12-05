### Deploy live checks wait out the GitHub Pages build queue

- `deploy-blog.yml`, `deploy-root.yml` and `deploy-products.yml` retried their post-publish live check for only about a minute, and plain `--retry` never retries an HTTP 404. With Actions congested, the Pages rebuild queued longer than that, so the products deploy failed on 2026-12-03 even though the publish had succeeded.
- The checks now use `--retry 90 --retry-delay 20 --retry-all-errors`, which bounds the wait at about 30 minutes. The content assertions after each curl still fail closed.
