---
category: Testing & coverage
---

# Freeze Go regression sources only after a compile preflight

A frozen regression pair does not prove a fix if the candidate package fails to
compile before the assertions run. In the helper summary work, a new
`fmt.Sprintf` call landed without the `fmt` import. The green replay then failed
at package build time with `undefined: fmt`, so zero tests ran. Record that as an
inconclusive green result, not a pass or a behavioral regression.

Before sealing a red/green source pair, run a compile-only check against the
exact candidate revision. Keep the test bytes identical between baseline and
candidate, and only interpret semantic outcomes after the test binary builds.
