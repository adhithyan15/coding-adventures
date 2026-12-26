- Validate scopes as colon-delimited `[A-Za-z0-9_-]` (`smart_home:read`),
  mirroring `chief-of-staff-host-runtime`'s `validate_capability` exactly. Note
  the separator differs from a tool identifier's dot; `smart_home:read` is a
  capability and `smart_home.discover` is a tool.
