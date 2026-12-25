- `VaultToolBridge`, binding `vault.request_lease` and `vault.request_direct`
  to a `ChiefVaultRuntime` and a trusted `VaultDirectDelivery` adapter. Cheap to
  clone; both fields are `Arc`.
