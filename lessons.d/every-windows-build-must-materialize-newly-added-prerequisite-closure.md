---
category: BUILD files & dependency management
---

# Every Windows BUILD must materialize newly added prerequisite closure

A `BUILD_windows` file is a complete recipe; it does not inherit setup commands
from the Unix `BUILD`. When Engram's dependency closure gained
`typescript/test-bootstrap`, the Unix recipe installed and built it but the
Windows recipe did not. The repository-wide metadata validation then failed on
Windows while checking the Kiln incremental-hash PR, before the hash-selection
code ran. The unrelated PR exposed stale platform-front metadata.

When a package adds a local prerequisite, update each existing platform recipe
with the full leaf-to-root install and build steps needed by a clean standalone
run. Validate the Windows front itself (for example, by snapshotting it as a
temporary Linux front for metadata validation); that check does not claim the
commands were executed on Windows.
