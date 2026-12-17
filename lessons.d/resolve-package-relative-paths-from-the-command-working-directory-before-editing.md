---
category: Python
---

# Resolve package-relative paths from the command working directory before editing

An edit script used repository-relative paths while its command ran in a leaf
package. It failed before writing, then the independent test command ran against
the preserved files. Check the command working directory and make edit paths
relative to it; keep edit success and subsequent verification sequential.
