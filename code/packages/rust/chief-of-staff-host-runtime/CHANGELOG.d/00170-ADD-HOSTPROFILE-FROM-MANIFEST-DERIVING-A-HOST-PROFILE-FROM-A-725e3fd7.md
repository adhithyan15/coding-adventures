- Add `HostProfile::from_manifest`, deriving a host profile from a verified
  agent manifest so the surface a supervisor enforces comes from bytes inside
  the integrity boundary rather than operator config.
