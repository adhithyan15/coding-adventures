## 0.1.0

- Initial neutral conformance corpus `markov-chain-v1` (37 literal vectors):
  training & probability accumulation, Laplace/Lidstone smoothing, order-2/3
  k-grams, embedded-`\u0000` token disambiguation, astral Unicode `train_string`,
  deterministic injected-draw sampling over ascending Unicode scalar order,
  ergodic stationary distributions (including order-2 aperiodic cycle), and
  closed error & non-ergodic witnesses (empty, sink, reducible, periodic).
