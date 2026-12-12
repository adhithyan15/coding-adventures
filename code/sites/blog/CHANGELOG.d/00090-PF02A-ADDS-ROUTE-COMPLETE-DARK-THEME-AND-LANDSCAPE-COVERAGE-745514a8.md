- PF02a adds route-complete dark-theme and landscape coverage. Reports bind each
  finding and completed viewport cell to a named theme/orientation context and
  full viewport dimensions, and the real browser verifies the matching media
  queries before accepting evidence. Missing, duplicate, unexpected or failed
  cells prevent a PASS. A dark-only overflow fixture proves the new theme checks
  can catch a defect invisible to the light baseline. Zoom, reflow, keyboard,
  touch, print, forced-colors and script-enabled interactions remain NOT_RUN.
  Reports derive `statesRun` from completed probes; contexts with no completed
  probe are recorded as `NOT_RUN`. Report assembly rechecks every route against
  the required matrix, including callers that provide a pre-finalized route.
