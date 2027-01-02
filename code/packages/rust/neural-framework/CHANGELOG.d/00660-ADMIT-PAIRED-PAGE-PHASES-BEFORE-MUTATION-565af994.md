## [Unreleased] — Admit paired page phases before mutation

Give callers an opt-in sparse update admission callback with exact page
read and stage extents and per-phase page buffer demand. Refuse before
reading the router or before mutating either page after selecting an
expert. Retain the existing unconditional update entry point.
