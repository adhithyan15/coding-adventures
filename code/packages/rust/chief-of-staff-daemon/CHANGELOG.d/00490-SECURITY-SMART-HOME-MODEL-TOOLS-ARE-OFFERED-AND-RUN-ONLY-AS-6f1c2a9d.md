- **Security: smart-home model tools are offered and run only as the host's
  signed manifest allows** (D18V V-D2b; #22148). Every host used to be shown
  all ten tools, with operator grants as the only authority. A tool now needs
  to be named in `allowed_tools`, with its capability in `tool_capabilities`
  and its tier within `privilege_tier`, on both `ListModelTools` and
  `ExecuteTool`; the grant and the Tier 2 approval still apply. Hosts that use
  smart-home tools must declare them, and a package that cannot be verified
  gets none.
