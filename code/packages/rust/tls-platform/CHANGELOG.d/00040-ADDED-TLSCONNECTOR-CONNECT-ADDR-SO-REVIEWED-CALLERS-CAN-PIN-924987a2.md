- Added `TlsConnector::connect_addr` so reviewed callers can pin a socket
  address while retaining the canonical server name for SNI and certificate
  verification.
