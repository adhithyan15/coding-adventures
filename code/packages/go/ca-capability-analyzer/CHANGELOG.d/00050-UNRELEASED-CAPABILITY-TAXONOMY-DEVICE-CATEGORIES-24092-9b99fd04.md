## Unreleased - Capability taxonomy: device categories (#24092)

- Accept the seven device categories (`audio`, `clipboard`, `gpu`, `serial`,
  `bluetooth`, `hid`, `notification`): 36 valid pairs, 270 rejected.
- Reject the whole manifest, in both loaders, when a device or `web-storage:`
  target does not fit its closed grammar.
- A `web-storage:` declaration covers no detected file access.
