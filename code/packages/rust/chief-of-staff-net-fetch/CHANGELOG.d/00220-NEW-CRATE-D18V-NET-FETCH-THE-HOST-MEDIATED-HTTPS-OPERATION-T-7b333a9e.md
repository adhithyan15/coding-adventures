- **New crate**: D18V `net.fetch`, the host-mediated HTTPS operation that a
  Chief vault lease is redeemed into. Before this crate, a `vault.request_lease`
  receipt had nowhere to go: no production tool accepted a `VaultRef`
  (#13980, P1.4c).
