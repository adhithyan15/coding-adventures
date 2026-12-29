---
category: Compiler / VM / language pipeline
---

# Diagnostic phases must follow the failing ownership stage

Independent Pomsky choice review found shared diagnostic helpers hard-coded Lowering for every budget and Decoding for every storage refusal. Matching stayed bounded, but the public phase field misidentified preparse guards and IR storage failures.

Carry the current ownership stage in the private shared ledger: Admission during token guards, Decoding during semantic conversion, Lowering during IR admission/emission. Map semantic/range storage refusal to Decoding and IR/edge storage refusal to Lowering. Assert the phases with owned stage faults and limits. Static, bounded messages and correct categories do not excuse an inaccurate stage field.
