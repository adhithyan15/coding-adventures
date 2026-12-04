---
category: Build system
---

# Route the Java Board VM protocol package from its shared contract inputs

The Java Board VM protocol package now selects from the BVM12 foundation spec,
BVM01 wire contract, BVM09 corpus spec, shared v1 TSV, and independent Python
reference. The same exact input list is exported to Kiln and included in the
fallback package hash.
