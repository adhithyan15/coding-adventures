Refresh package-duration baselines from recent full CI runs.

Updated `code/specs/data/ci-package-durations.json` from 45 Linux shard logs in completed main schedule runs `46201547490`, `46158432284`, and `46114842748` from 2026-11-28. Each weight is the median of measured `BUILT` report rows; `FAILED` and `DEP-SKIP` rows do not contribute. Retained measured `0.0s` medians as reported; the existing shard-weight planner applies its minimum scheduling weight.
