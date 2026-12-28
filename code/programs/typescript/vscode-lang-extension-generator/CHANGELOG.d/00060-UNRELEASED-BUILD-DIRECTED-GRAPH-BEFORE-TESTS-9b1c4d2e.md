- BUILD now builds `directed-graph` before the tests. Its package `exports`
  point Node at `dist/`, which the Node test runner loads.
