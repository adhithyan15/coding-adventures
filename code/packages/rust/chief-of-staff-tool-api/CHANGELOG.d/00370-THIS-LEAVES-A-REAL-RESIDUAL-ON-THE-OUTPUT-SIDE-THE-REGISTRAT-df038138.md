- **This leaves a real residual on the output side.** The registration gate
  refuses tools that DECLARE a peer identity, which is precisely not the hole
  case: `tools_naming_another_agent` uses only the named half and discards the
  holes, so all eleven hole-carrying tools remain in `v1_agent_tool_catalog`
  and an `Any` output can return `{"entries": [{"agent_id": "peer-7"}]}`
  unchallenged. S-I7's first clause is unenforced wherever an output has an
  `Any` position. Tracked separately; the fix is either to exclude
  hole-carrying tools from the V1 catalog or to scope the
  principals-are-legitimate exemption per tool instead of globally.

