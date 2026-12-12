---
category: Security boundaries
---

# Native metadata must follow the loader-selected program table mapping

VER35i's first passive ELF reader required one readable offset-zero header LOAD
and a matching optional PT_PHDR, but did not reject another LOAD whose file
range contained the program-table start. Independent security review found the
gap: Linux selects AT_PHDR from the last LOAD containing that file offset, and
glibc uses it for load-base interpretation. Non-overlapping virtual pages alone
did not establish that the checker and loader used the same table mapping.

Count every LOAD containing the program-table start, require exactly one that
contains the complete table, and bind it to the admitted offset-zero first
header LOAD. Require canonical LOAD order too. A passive metadata-only refusal
control covers the alias; no fixture is executed. Before trusting native
metadata, model the loader's selection rules rather than a convenient unique
mapping chosen only by the checker.

All original statement/branch controls passed before this review finding;
coverage did not model the alternate loader selection. Keep semantic passive
controls alongside coverage. Likewise, require explicit non-executable stack
metadata rather than assuming a missing header has a safe host default.
