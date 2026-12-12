---
category: Testing & coverage
---

# TeX token patches must match existing glue suffixes before inserting new stretch

A shared chapter-contents patch matched only `\rightskip\@pnumwidth` in three preambles that already appended `plus 1fil`. Inserting `plus 2em\relax` left the old suffix as literal page text and caused hundreds of underfull lines. A bilingual fixture missed the non-bidi definition. Match through the following assignment token so existing glue remains intact, and exercise the actual affected preamble definitions in native PDF tests. Full-corpus warning scans must remain acceptance gates even when every compiler exits successfully.
