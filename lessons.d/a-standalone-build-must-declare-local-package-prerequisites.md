---
category: BUILD files & dependency management
---

# A standalone BUILD must declare local package prerequisites

The Go build planner validates standalone dependency references independently of
whether a package's own commands pass. In the sensor-gap baseline, literal
Python tests and Ruff passed, but planner validation reported missing
`python/csv-parser` and `python/rank-statistics` prerequisites. Keep the
test-bootstrap prerequisite and add every local package reference the planner
reports; rerun the real plan validator before treating package metadata as
complete.
