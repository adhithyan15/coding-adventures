- Checked at REGISTRATION, on the definition in hand, not at profile
  construction. A first attempt gated `HostProfile::from_manifest`, which has
  no production callers -- every profile reaching a live agent comes from
  `OrchestratorProfile::from_json`, which builds `HostProfile` struct-literally,
  or from `HostProfileRuntime::new`. A boundary on a path nothing takes repeats
  the error it was meant to fix.
