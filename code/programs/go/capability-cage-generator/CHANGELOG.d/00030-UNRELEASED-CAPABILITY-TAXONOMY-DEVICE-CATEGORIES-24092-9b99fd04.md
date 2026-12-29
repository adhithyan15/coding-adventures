## Unreleased - Capability taxonomy: device categories (#24092)

- Accept the device pairs as valid input, then fail generation with a clear
  message: no provider can be generated for them yet. `web-storage:` targets
  fail the same way.
- **Behaviour change:** newly generated wildcard `fs` methods refuse
  `web-storage:` paths.
