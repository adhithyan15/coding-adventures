---
category: Cross-platform & Windows BUILD_windows
---

# Linux-pinned test identities still need host-absolute fixture paths

The NN59 installed-plan preflight describes a Linux profile, but its test
controller first constructs `pathlib.Path` bindings on the host running the
suite. A root-relative spelling such as `/fixture/neutral` is absolute on
POSIX and not absolute on Windows, so the dataclass rejects the fixture before
the portable plan validator runs.

Build synthetic host bindings beneath a resolved temporary directory. After
the controller constructs its plan, serialize the synthetic Linux identity
paths as canonical POSIX absolute strings. Keep the Linux runtime pin and the
production absolute-path checks intact. Separate successful native capture
tests from portable zero-test rejection controls; never let a skipped native
test turn an empty observation into an accepted result.
