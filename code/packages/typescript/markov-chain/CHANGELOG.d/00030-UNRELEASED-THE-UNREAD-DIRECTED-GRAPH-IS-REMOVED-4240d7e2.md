## Unreleased — the unread directed graph is removed

### Removed

- The internal `Graph` from `@coding-adventures/directed-graph` that
  `MarkovChain` filled during training and never read, and with it the
  package's only runtime dependency. The transition map already holds the
  chain's topology: a row lists exactly the states its context reaches.

### Fixed

- The chain no longer inherits the graph's limits. The contract-conforming
  directed-graph caps a graph at 65,536 nodes by default and refuses control
  characters, the empty string and lone surrogates in node names, so it
  refused every order-2 or higher context key (they are joined with NUL)
  and any chain with more states than its limit. New tests train on 70,000
  states and on control-character and empty-string states.

### Changed

- `BUILD` and `BUILD_windows` no longer install `../directed-graph`;
  `package.json`, `package-lock.json` and the README drop it.

---

