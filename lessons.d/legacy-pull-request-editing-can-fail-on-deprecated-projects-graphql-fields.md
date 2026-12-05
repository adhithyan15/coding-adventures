---
category: Repo policy / workflow reminders
---

# Legacy pull request editing can fail on deprecated Projects GraphQL fields

- category: Repo policy / workflow reminders

With the installed GitHub CLI 2.46, `gh pr edit --body-file` failed before mutation because its GraphQL query requested `repository.pullRequest.projectCards`, a deprecated Projects classic field. When that happens, verify the PR body was not changed and use the configured GitHub update-pull-request connector if available; otherwise use a supported API path. This is a version-specific failure mode, not a claim that every `gh pr edit` call fails.
