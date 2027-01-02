---
category: Python
---

# Do not assume an external time binary exists on the training host

The first long-run launcher assumed `/usr/bin/time` existed and exited before
generation because this minimal host has only the shell timing keyword. Use
the shell's `time` wrapper or Python standard-library resource measurements;
probe optional external tools before depending on them. Application reports
retain their own measured resources, and failures must stop dependent stages.
