---
category: Repo policy / workflow reminders
---

# Mark generated PDFs as binary before staging to preserve their verified bytes

A generated research PDF was initially classified as text during staging. Git then reported PDF stream/xref bytes as whitespace errors, and text normalization could change an already verified artifact. A filename extension alone does not force Git binary handling.

Declare the specific PDF binary in .gitattributes before staging or re-stage it after the declaration. Never trim, decode or normalize PDF bytes to satisfy a text check. Verify the staged blob digest against the visually reviewed PDF and retain the editable source so reviewers can inspect the content.
