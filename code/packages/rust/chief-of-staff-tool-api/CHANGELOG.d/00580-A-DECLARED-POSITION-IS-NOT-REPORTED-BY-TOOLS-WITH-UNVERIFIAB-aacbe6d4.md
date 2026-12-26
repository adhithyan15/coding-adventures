- A declared position is NOT reported by `tools_with_unverifiable_schema`,
  because an identity cannot be supplied there under a key that names one.
  That is the whole of what it buys: both walkers match key NAMES and neither
  inspects values, so `{"arguments": "agent:peer-7"}` passes a declared
  position exactly as it passes an `Any`.
