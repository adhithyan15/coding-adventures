## 0.1.0

- Initial Haskell lane of DT28 `markov-chain` (`base` + `containers` boot
  libraries only, `capabilities: []`): pure immutable `MarkovChain` keyed by
  `Map Context (Map State Double)` (`Context = [State]`, immune to `\u0000`
  collisions), Unicode scalar `trainString`/`generateStringWithDraws`,
  deterministic injected-draw sampling in ascending Unicode scalar target order,
  and ergodic `stationaryDistribution` / `stationaryContextDistribution`
  enforcing stochastic row closure, irreducibility, and aperiodicity.
- Standing Rule #20 compliance: centralized `MarkovChain.Constants` and
  `MarkovChain.Messages`, closed 8-variant `MarkovError` ADT with zero caller
  payload reflection, and CWE-400 bounds on order, smoothing, states, contexts,
  sequence/generation lengths, and power iterations.
- Verified against all 34 `markov-chain-v1` conformance vectors, 5-Class
  Security Showcase, 200-case deterministic LCG property tests, and
  10,000-iteration fuzz loop.
