## Unreleased — WX-E test isolation

- The WX-E evidence test fixture now serializes generated-suite manifest snapshots and direct table-statistic helpers through one test-only guard. This prevents parallel libtest cases from overwriting the generated harness's shared table-stat map; evidence producer behavior is unchanged.
