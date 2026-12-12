# D204: Scope OCaml bootstrap mutation tests to their owning CI jobs

The generic CI OCaml bootstrap tests now mutate the exact named job and step
they cover, so a later unrelated job with duplicate checkout literals cannot
intercept the attack. Coverage remains for both the `build` job and the OCaml
capability-gate job. The tests also assert that unrelated job text is unchanged
and that all three previously redirected build mutations still fail validation.
No production validator or workflow behavior changed.
