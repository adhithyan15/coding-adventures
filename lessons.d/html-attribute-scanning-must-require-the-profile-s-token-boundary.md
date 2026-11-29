---
category: Dart
---

# HTML attribute scanning must require the profile's token boundary

When porting a permissive legacy attribute reader, preserve its exact token
boundary and name-character predicates. HWEB00's archived reader requires
ASCII whitespace between attribute names, accepts only ASCII letters at the
start and letters, digits, or hyphens afterward, and stops at malformed
transitions. The assurance suite showed that a scan-until-delimiter loop
accepted `name` attached directly after a quoted value and swallowed
punctuation into an attribute name. Require whitespace before each new name,
scan only the profile's name characters, and stop at the first malformed
transition while retaining attributes already parsed.
