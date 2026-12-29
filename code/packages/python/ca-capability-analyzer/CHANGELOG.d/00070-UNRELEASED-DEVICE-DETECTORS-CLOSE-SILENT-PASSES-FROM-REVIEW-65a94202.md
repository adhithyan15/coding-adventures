## [Unreleased] - Device detectors: close silent passes from review (#24092)

### Fixed
- Literal `getattr` on a process module resolves; a computed name, a process
  module used as a bare value and names from `from os import *` or
  `from subprocess import *` are UNRESOLVED.
- `asyncio.subprocess.create_subprocess_exec` / `_shell` and `pty.spawn` are in
  the tables.
- Evidence is escaped and capped at 120 characters.
