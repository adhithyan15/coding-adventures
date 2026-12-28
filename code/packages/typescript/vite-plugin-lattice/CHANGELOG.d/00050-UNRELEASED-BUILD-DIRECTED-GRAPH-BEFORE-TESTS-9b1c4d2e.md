- BUILD now builds `directed-graph` before the tests. Its package `exports`
  point Node at `dist/`, so the real `vite build` test could not load the
  Lattice compiler chain without it.
