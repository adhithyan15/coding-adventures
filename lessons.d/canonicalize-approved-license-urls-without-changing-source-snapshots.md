---
category: Python
---

# Canonicalize approved license URLs without changing source snapshots

The first source-bank validation accepted only HTTPS Creative Commons URLs.
Two previously verified CC BY training articles retain HTTP license URLs, so
the source survey failed closed even though their original license evidence
was valid. Validate the exact allowlisted CC BY versions under either scheme;
do not alter original attribution or source snapshots to satisfy the check.
Continue rejecting noncommercial/no-derivatives and unknown license paths.
