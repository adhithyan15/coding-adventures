---
category: Compiler / VM / language pipeline
---

# Confirm flavor-specific singleton class codegen with the official compiler before carrying literal normalization across

An early source-reading hypothesis, also described publicly by the coordinating
agent before verification, treated every canonical singleton Pomsky class as a
literal and predicted that CR would become LF. Draft tests and lowering encoded
that prediction. Independently frozen raw-membership cases and the official
Rust-flavor compiler disproved it: singleton and duplicate CR both emit `\\r`.
The coordinating agent corrected the premature statement after these observations.

Read the helper as well as its call site. At the pinned v0.12.0 source,
`UnicodeSet::try_into_char` explicitly excludes CR. `RegexCharSet::codegen` then
escapes a singleton directly with `literal::codegen_char_esc`, bypassing the
`Regex::Literal` normalization loop. No flavor guard or source/binary mismatch
was needed to explain the result. The corrected finite membership regression
fails the speculative implementation; the fix preserves CR in all sets. Retain
an owned wrong-normalization control and distinguish source hypotheses from
verified observations in future summaries. None of this reproduces the complete
upstream build or proves general compatibility.
