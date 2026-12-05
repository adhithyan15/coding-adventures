---
category: Testing & coverage
---

# A path-policy positive test must create the exact derived candidate

The D216 Windows parser derives the optional pin from `<sysroot>\lib` and
admits it only when that exact directory exists and is an ordinary directory
on a fixed drive. The native test created `<sysroot>\lib64\rustlib\<host>\lib`
and `<sysroot>\bin`, then asserted that `<sysroot>\lib` had been returned.
It had never created the candidate. The validator correctly refused the
missing directory, so the test reported `None` where it expected a path.

Build a positive path-policy fixture from the same path the implementation
derives, including the final directory itself. Keep distinct neighboring
paths distinct (`lib64` is not `lib`), and retain the real native drive-type
query in the positive control. Injected drive-type values belong only in the
negative controls. This makes a positive assertion prove that all its stated
preconditions were actually arranged by the test.
