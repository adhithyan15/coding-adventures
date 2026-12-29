## Unreleased - Capability taxonomy: device categories (#24092)

- Accept the seven device categories and enforce their target grammars and the
  `web-storage:` form; a bad target rejects the whole manifest.
- A `web-storage:` declaration covers no detected file access.
- Disambiguate generated witness names for any colon-bearing target, not only
  `net` ones.
