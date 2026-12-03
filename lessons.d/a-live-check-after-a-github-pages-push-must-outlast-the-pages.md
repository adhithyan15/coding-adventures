---
category: CI & GitHub Actions
---

# A live check after a GitHub Pages push must outlast the Pages build queue

### What happened

The products-site deploy (#20600's first run on main, 2026-12-03) pushed every
file to `gh-pages`, then its "Assert bounded live availability" step ran
`curl --fail --retry 6 --retry-delay 10`. GitHub Pages rebuilds `gh-pages` in its
own Actions job (`pages-build-deployment`), and with runners congested that job
sat queued for minutes. The site answered 404 for the whole window. Plain
`--retry` does not even retry an HTTP 404, so the deploy failed although the
publish itself had succeeded. The blog and landing deploys had the same step.

### The fix

All three deploy workflows now use
`--retry 90 --retry-delay 20 --retry-all-errors`. `--retry-all-errors` makes curl
retry the 404, and 90 tries at 20 s bound the wait at about 30 minutes. The
content checks after the curl (title or generator meta) still fail closed on a
wrong page.

### What to do differently

A post-publish check measures something we do not control, so give it a window
sized for the platform's worst queue, not its usual latency. Make sure the retry
flag actually covers the "not yet" status (404 here). A short window turns
infrastructure congestion into a red deploy that looks like a broken site.
