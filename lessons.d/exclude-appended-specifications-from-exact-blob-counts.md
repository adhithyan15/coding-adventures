---
category: Repo policy / workflow reminders
---

# Exclude appended specifications from exact blob counts

A fresh delivery appendix described all twelve earlier non-policy inputs as
exact file identities while that same appendix intentionally changed the
specification. The complete earlier specification prefix was preserved, but its
new blob was necessarily different. This was caught during preparation before
new checks or independent review; production, tests and policy were unchanged.

Count the eleven non-specification, non-policy file identities separately from
the complete specification prefix. Derive both sets from the actual paths and
exact Git mode/blob entries, then measure appended bytes and lines. A preserved
prefix and an unchanged file are different proof claims; never combine their
counts or describe an appended specification as the same blob. Correct the
current appendix without altering any historical normative prefix.
