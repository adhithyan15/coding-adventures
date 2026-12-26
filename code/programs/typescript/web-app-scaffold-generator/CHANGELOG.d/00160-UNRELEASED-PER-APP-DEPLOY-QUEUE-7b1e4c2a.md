## [Unreleased] - Per-app deploy queue

- A generated deploy workflow queues as `deploy-<slug>`, and only its
  publishing job joins the repository-wide `gh-pages-deployment` queue.
