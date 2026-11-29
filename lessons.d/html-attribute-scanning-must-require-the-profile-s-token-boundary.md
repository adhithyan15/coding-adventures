---
category: Dart
---

# HTML attribute scanning must require the profile's token boundary

When porting a permissive legacy attribute reader, preserve its exact token
boundary and name-character predicates. HWEB00's archived reader requires
ASCII whitespace between attribute names, accepts only ASCII letters at the
start and letters, digits, or hyphens afterward, and stops at malformed
transitions. A generic scan-until-delimiter loop can silently accept attached
attributes or punctuation as part of a name.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
