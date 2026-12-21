- Deliberately NOT derived from `allowed_tools`. Deriving would make the
  capability check always pass for an allowed tool, and would destroy the
  property it exists for: a new version of a tool that starts requiring a new
  capability is denied until the manifest is re-signed, so a tool cannot
  silently widen what it does to already-approved agents.
