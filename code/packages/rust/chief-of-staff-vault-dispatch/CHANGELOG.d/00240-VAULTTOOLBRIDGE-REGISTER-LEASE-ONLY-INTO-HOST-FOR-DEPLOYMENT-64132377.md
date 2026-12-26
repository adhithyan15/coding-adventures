- `VaultToolBridge::register_lease_only_into_host`, for deployments with no
  trusted `VaultDirectDelivery`. `request_direct` without one has nowhere to
  deliver, and registering it against a permissive stub would be strictly worse
  than leaving it out — the agent would see a working direct-delivery tool while
  the secret went nowhere. This is not a hole in the pair registration's
  all-or-nothing rule: that rule is about partial FAILURE, while this is a
  deliberate subset, chosen up front and complete in itself. They are separate
  named operations so a reader can tell which one a call site meant. D18D 7.1 V4
  amended to match.

### Changed

