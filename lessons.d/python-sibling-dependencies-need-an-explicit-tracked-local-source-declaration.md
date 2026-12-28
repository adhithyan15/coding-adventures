---
category: BUILD files & dependency management
---

# Python sibling dependencies need an explicit tracked local source declaration

### Failure

PR #23927 passed package controls but the repo metadata job rejected the existing
artifact-transport dependency as an unapproved external name (#23951). A version
requirement and explicit sibling installation in BUILD do not establish local
provenance to the dependency inventory.

### Correction

Declare the exact sibling in `[tool.uv.sources]`; the unchanged policy verifies
that it resolves inside the repository to a tracked project. Keep the publishable
version requirement and BUILD dependency edges. Qualify the full policy plus a
removed-mapping control, packaging and package suite before release. Never add a
local name to the external allowlist or weaken the policy to hide this omission.
