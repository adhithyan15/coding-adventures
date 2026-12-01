# D202b: Carry typed origin through ordinary subject controls

Ordinary unmonitored exhaustive, property, and fuzz subject controls now carry
typed results from actual evaluations to their private negative-control
decision. Only an actual `V::Bool(false)` counts as a semantic refutation.
Property shrinking and fuzz minimization retain the first original failure
origin, so later probes cannot donate a witness. An empty-domain or
zero-admission member remains inconclusive and cannot claim a later member's
witness. Public verdicts, stats, and manifest fields keep their existing
shape. Packages with any WX-F driver binding and the remaining monitor, table,
example, and other suite profiles remain open for the rest of D202b.

The D202a real-writer regression checks healthy exhaustive/property/fuzz rows
separately from faulted controls. It verifies that `zero_echo` has
`verdict=fail`, `cases=0`, and `discarded=2` in exhaustive mode (and 100
discarded draws in property mode), without a failure-id field, while the
healthy `echo_is_identity` row passes with two exhaustive cases. Under the
selected `echo/bool-field-flip` controls, the admitted actual refutation is the
caught member; the `never` control remains uncaught. Direct production-core
tests cover original property/fuzz failures followed by probes of the opposite
typed outcome. No manifest schema fields were added.

Focused D202a writer/generator tests, the unchanged D171 role/driver
regeneration check, and strict Clippy pass. Monitor, table, driver, example,
and other suite profiles remain open. Other enabled grammar fixtures and the
stale external harnesses still need final regeneration and compatibility checks
after the shared-generator freeze; no adopter evidence was replayed.
