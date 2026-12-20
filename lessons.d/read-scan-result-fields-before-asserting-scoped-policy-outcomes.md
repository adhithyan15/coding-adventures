---
category: Python
---

# Read scan result fields before asserting scoped policy outcomes

A delivery script correctly ran the filename registry command but guessed an
oversize attribute on ScanResult. The assertion script failed, so no scoped
policy or following registry-contract result was claimed from that attempt.

Read the result dataclass first. Assert scanned, findings, skipped_large and
unreadable with their real names, and rerun every dependent check after an
assertion error. Gate sequential validation commands on their actual exits.
