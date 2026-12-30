## Validate input and literal tensor declarations

Require each input and literal descriptor to match its canonical tensor
table entry. Reject missing or conflicting literal declarations before
walking operations.
