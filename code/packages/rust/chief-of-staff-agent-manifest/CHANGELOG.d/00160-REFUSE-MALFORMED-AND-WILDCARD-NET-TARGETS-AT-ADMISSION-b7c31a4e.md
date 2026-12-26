- **Breaking:** `net:dns` and `net:connect` targets are now validated (D18V
  V-A0). Wildcards, IP literals, URL syntax and a missing or out-of-range port
  are refused with `InvalidField("capabilities[].target")`, so a signed package
  that declares one is no longer admitted. `net:listen` is not validated.
  `valid_net_target` is public so manifest producers apply the same rule.
