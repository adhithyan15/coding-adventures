- `StreamReactorOptions::accept_connections` (default `true`). When `false`, the
  reactor still binds a listener (the constructor requires one) but never enables
  accept interest on it, so it serves only adopted connections — used by the
  macOS/BSD fan-out worker reactors so a direct connect to a worker's throwaway
  port is left unaccepted (closing it as an ingress) rather than served.
