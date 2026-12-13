# Refuse `profile hardware` documents (VER04w slice 2)

Lowering refuses a hardware-profile document with the W0809 sentence naming lane
`corpus-v2`, and the CLI maps the parser's lane refusal to the same `level`
error. `Bits` type arms are explicit in `scan_type` and `resolve`.

Review round: `claim_domains`, `resolve_claim`, `resolve_claim_in` and
`enumerate_analysed` refuse a hardware file too (the domain resolver of
`warrant-grammar` already did).
