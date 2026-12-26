## Unreleased — measure allocation in the wire preflight test

### Changed

- The preflight test measures peak memory instead of patching `json.dumps` and `base64.b64encode`, with a negative control. No production change (CI-S16, #22857).

