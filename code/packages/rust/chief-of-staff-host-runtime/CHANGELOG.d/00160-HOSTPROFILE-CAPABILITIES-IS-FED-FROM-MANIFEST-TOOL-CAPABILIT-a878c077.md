- `HostProfile::capabilities` is fed from `manifest.tool_capabilities`, never
  from `manifest.capabilities`: the first holds D18D scopes like
  `smart_home:read`, the second holds spec-13 operating-system triples like
  `fs:read:/x`. Crossing them would grant tool access on the strength of an
  unrelated operating-system declaration.

