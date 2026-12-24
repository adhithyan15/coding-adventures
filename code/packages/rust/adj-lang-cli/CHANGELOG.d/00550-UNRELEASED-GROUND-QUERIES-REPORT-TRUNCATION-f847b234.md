## [Unreleased] - ground queries report a search that gave up

- When a ground query's own search, or one for its evidence, hits the resolver
  limit, the output carries `truncated_queries` and the decision is not
  `determinate` (reason `search_limit_exceeded`).

- The extra search that looks for a truncated ground query is bounded, and runs
  only for queries with no prior or contribution clauses.

- Those searches share one budget, uncertainty domains are probed as
  aggregation reads them, and each term is searched once.

- Security: `--explain` searches ground queries under a budget, and a query
  whose support search gave up is listed in `truncated_queries`.
