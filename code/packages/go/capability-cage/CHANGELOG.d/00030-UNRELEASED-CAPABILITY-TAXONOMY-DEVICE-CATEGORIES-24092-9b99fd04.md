## Unreleased - Capability taxonomy: device categories (#24092)

- Add the seven device categories and their closed target grammars.
  `NewManifest` panics on a target outside its grammar.
- Device targets are compared as whole strings and never reach the path or
  host:port matcher.
- The secure file providers refuse `web-storage:` targets.
- `matchGlob` is iterative and O(n*m); the recursive matcher was exponential
  in the number of stars. Its results are unchanged.
