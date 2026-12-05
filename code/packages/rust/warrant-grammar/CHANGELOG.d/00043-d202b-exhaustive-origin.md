# D202b: Carry typed origin through ordinary subject controls

Ordinary unmonitored exhaustive, property, and fuzz subject controls, plus
ordinary example controls in packages without monitors, postconditions, or
WX-F driver bindings, now carry typed origin from actual evaluations to their
private negative-control decision. Only an actual admitted `Bool(false)` is a
semantic refutation. Example classification uses `Some(false)` for detection,
`Some(true)` for no detection, and `None` for an unavailable value or panic.
The public example still evaluates once, projects through `truthy()`, and
preserves its panic behavior. Property shrinking and fuzz minimization retain
the first original failure origin, so later probes cannot donate a witness.
A zero-case or zero-admission member remains inconclusive and cannot claim a
later member's witness. Public verdicts, stats, and manifest fields keep their
existing shape. Monitored examples, monitor, postcondition, table, role-bearing,
driver, and other suite profiles remain open for the rest of D202b.

The D202a real-writer regression checks healthy exhaustive/property/fuzz rows
separately from faulted controls. It verifies that `zero_echo` has
`verdict=fail`, `cases=0`, and `discarded=2` in exhaustive mode (and 100
discarded draws in property mode), without a failure-id field, while the
healthy `echo_is_identity` row passes with two exhaustive cases. Under the
selected `echo/bool-field-flip` controls, the admitted actual refutation is the
caught member; the `never` control remains uncaught. Direct production-core
tests cover original property/fuzz failures followed by probes of the opposite
typed outcome. No manifest schema fields were added.

Focused D202a/D202b writer and generator tests, the unchanged D171
role/driver and WXH regeneration checks, and strict Clippy pass. Other enabled
grammar fixtures and external harnesses still need final regeneration and
compatibility checks after the shared-generator freeze. The 21 external
fuzz-negctl harnesses counted during D202a are an interim inventory, not the
final affected-output inventory. No adopter evidence was replayed.
