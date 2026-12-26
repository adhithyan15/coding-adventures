## [Unreleased] - resolver stack bounded by frames, not only rule depth

- Fix #13894: `enumerate_all`'s `solve` / `solve_body` recursion is now capped by a second
  counter, `MAX_RESOLVER_FRAMES` (256), incremented on every native recursive call. Previously
  only `MAX_SLD_DEPTH` (rule applications) was checked, but a two-conjunct recursive body
  (`p :- t, p`) costs ~3 frames per level (~1.1 MiB of debug stack at depth 128), so the process
  aborted with a stack overflow before the cap could fire and the CLI emitted no JSON. The
  search now abstains (`ResolutionLimitExceeded` -> `truncated` -> `search_limit_exceeded`).
  Trade-off: a legitimate chain of two-conjunct rules nested deeper than ~85 levels now
  abstains rather than proving; abstention is the safe direction and is reported as a limit.
- Corrected the `MAX_SLD_DEPTH` doc comment, which wrongly argued no accepted program could
  reach the limit before the stack ran out. `MAX_RESOLVER_FRAMES` is exported.

