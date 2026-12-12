---
category: Repo policy / workflow reminders
---

# JavaScript regex literals and quoted strings need different escaping

A functions.exec regex literal used two backslashes before an opening
parenthesis, leaving an unterminated group and preventing the whole block
from executing. A regex literal needs one backslash for that parenthesis;
quoted string escaping follows different rules. Prefer includes() for a
simple literal API-name filter. Repair syntax and retry the entire block,
since none of its intended calls ran. The incident was first recorded outside
the frozen security-review checkout, then carried into this unfrozen shard.
