---
category: CI & GitHub Actions
---

# Workflow rollup tests must supply inherited variables read under nounset

During KILN10 selector validation, the unchanged native-resolver CI test suite
failed its current-head success control because the extracted workflow rollup
read `FULL_BUILD` under `set -u`. The test copied the local environment without
providing that variable. This was independent of the action-key gate changes:
neither the workflow rollup nor its test had changed.

An explicit `FULL_BUILD=false` rerun advanced to another missing setup value:
the VOS core Windows package-selection JSON. Neither run qualified the suite
as passing. A workflow script test should set every environment variable it
consumes, including empty JSON selections, rather than depend on the invoking
machine. Keep unrelated harness repairs separate from a package-selection
change, and report setup limitations without weakening the workflow's checks.
