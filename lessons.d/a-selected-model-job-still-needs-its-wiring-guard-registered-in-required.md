---
category: CI & GitHub Actions
---

# A selected model job still needs its wiring guard registered in required metadata

The NN58 job's selector and payload were present, but its Python wiring guard
was only run locally. Removing the dedicated NN58 runner step still passed forty
registered guards; the unregistered NN58 guard found the missing step. This was
a wiring-assurance registration gap, not proof that every model execution or
actual GitHub CI had been bypassed: the admission-test step remained.

Register the exact guard in the existing portfolio catalogue and pin that entry
from an independently required catalogue test. Exercise the real loader/runner,
absent and valid-target redirect controls, and a private workflow payload removal.
A selector input is not an executable registration. Keep sparse setup errors
separate: the first local catalogue test lacked tracked JSON files and had three
errors; after restoring thirteen exact tracked files, the actual RED had twelve
tests and one missing-registration failure, with no errors.

Registration also exposes the guard's import closure to the required metadata
job. Its previous developer-only PyYAML import was undeclared there. Retain an
actual denied-import RED; reuse the existing standard-library workflow-block
helpers and reject unreviewed YAML key/step profiles rather than silently
assuming a hosted dependency or weakening conditional-step checks.

A registered guard is still ineffective if its required metadata step ignores
failures. A private `continue-on-error: true` header passed the earlier oracle
while fifty-two checks remained green. Pin the recognized metadata header, not
only absence of `if`, and test continue-on-error, conditional and plain-command
`|| true` controls through the actual oracle. These finite profiles do not prove
arbitrary shell control-flow behavior or an observed GitHub CI bypass.
