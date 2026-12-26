## [0.1.0]

- The rotating store of RAD02 6.4 over an injected `FlashRegion`: atomic
  records, recovery, format, forced reset, the `keep_fallback` policy (#23388).
- Profiles: attempt counts, the counter region, the replay-ceiling table; a
  separate provisioning API behind the `provisioning` feature.
- Behind the `fake` feature: a fault-injecting fake flash and port
  conformance checks.
- Evidence on the fake only; nothing has been run on hardware.
