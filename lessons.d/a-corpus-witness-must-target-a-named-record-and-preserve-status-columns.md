---
category: Testing & coverage
---

# A corpus witness must target a named record and preserve status columns

While constructing the S22 cache witness, the harness first treated a trimmed
`git status --porcelain` string as though its leading status-column space were
still present. After that was corrected, a global search assumed the selected
key digest appeared only once, but two valid vectors intentionally share that
digest. Both were harness assertions, not product failures; the fixture was
restored after each attempt.

Target a data mutation by its record identity (here the uniquely named first
`minimal` vector), then prove the parsed structure differs only at the intended
field and the raw input differs by exactly one byte. When reading porcelain
status, preserve its fixed-width status columns or parse them explicitly instead
of applying `.strip()` and comparing against the untrimmed form.
