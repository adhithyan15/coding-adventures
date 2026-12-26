---
category: Supply chain & CI pinning
---

# A service retry does not fix a dependency audit finding

When npm audit reports a vulnerable transitive package, repeated failures do
not become transient just because the wrapper labels each attempt as a service
outage. Read the raw audit report and locate the manifest that feeds the
failing generated project. Fix the dependency resolution at that source, keep
the audit gate enabled, and verify the generated project's resolved tree.
