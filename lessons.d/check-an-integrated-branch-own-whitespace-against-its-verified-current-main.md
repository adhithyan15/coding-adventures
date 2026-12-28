---
category: Workspace & package metadata
---

# Check an integrated branch own whitespace against its verified current main

A qualification coordinator kept its original feature base for a whitespace
diff check after merging newer main. It reported trailing blank lines already
published on main, and correctly failed its aggregate result, even though the
feature's own patch had no whitespace errors.

For the own-patch whitespace gate, compare with the independently verified
current main that was actually integrated. Preserve the earlier failed result
and explain its scope; do not silently call it a pass or edit unrelated main
files to make the feature green. Dependency-policy ratchets may still use an
earlier trusted upper bound when that check is intentional and recorded.
