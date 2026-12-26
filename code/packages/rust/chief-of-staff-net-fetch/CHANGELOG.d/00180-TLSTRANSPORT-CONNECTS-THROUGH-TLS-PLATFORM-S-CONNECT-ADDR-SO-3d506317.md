- `TlsTransport` connects through `tls-platform`'s `connect_addr`, so SNI and
  certificate verification use the host name while the socket goes to the
  checked address. No redirects are followed.
