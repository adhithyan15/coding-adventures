# NETSIM-001 fixture-only edits select the Python network-stack reader

The build tool now treats the three deterministic network simulation fixtures
as exact external inputs for `python/network-stack`. Fixture changes select
only that reader for all-language plans, while Python-only plans remain
language-scoped. The package fallback hash includes the same three files so a
fixture edit cannot reuse a stale cache result. Nearby and lookalike paths do
not acquire the relation.
