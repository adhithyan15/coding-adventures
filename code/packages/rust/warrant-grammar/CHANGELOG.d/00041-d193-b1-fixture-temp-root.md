# D193: Canonicalize the B1 bytes fixture temp root

The shared B1 bytes-fixture test helper now canonicalizes the trusted system
temporary directory before creating its package and filtered-source scratch
roots. This keeps the fixture compatible with a symlinked `TMPDIR` while
leaving the production manifest writer's no-follow checks unchanged.
