---
category: Testing & coverage
---

# Evidence inventories must distinguish command records from retained artifact directories

The first independent KILN09 checker expected only 25 command JSON/stdout/stderr
triples in the evidence directory. The native recorder also retained bounded
ordinal artifact directories for inspecting completed compiler and link steps.
The checker therefore refused a successful real experiment before inspecting
its observations.

Admit only the fixed expected ordinal directories and their operation-specific
artifact names, with no-follow type checks and overall/child entry bounds,
while still requiring the exact command-file set. A numeric directory name
alone is not an admitted artifact role.
Read comparison artifacts through fixed case paths rather than report-supplied
paths. Uploaded diagnostics should explicitly select record and stream files;
retained SDK, archive and executable payloads must not enter the upload merely
because they share an evidence parent. Exercise the checker on the real output
layout and on copied evidence with missing streams or tampered artifacts.
