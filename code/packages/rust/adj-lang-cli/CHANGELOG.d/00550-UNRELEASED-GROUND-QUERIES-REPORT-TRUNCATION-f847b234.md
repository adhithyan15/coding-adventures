## [Unreleased] - ground queries report a search that gave up

- When a ground query's own search, or one for its evidence, hits the resolver
  limit, the output carries `truncated_queries` and the decision is not
  `determinate` (reason `search_limit_exceeded`).

