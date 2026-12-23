- There is no per-secret policy. `privilege_tier`, `allowed_agents`, and
  `allowed_mode` are unimplemented, and the tier and capability checks are
  per-tool and run once at registration. Any caller clearing the tool gate can
  request any registered secret in either mode, including leasing one intended
  to be direct-delivery only. Recorded in D18D §7.2.
