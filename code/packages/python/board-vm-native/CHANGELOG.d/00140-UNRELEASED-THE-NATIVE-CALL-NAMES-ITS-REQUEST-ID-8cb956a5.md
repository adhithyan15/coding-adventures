## Unreleased: the native call names its request id

### Changed

- The native frame builders return the request id they used, and a reply is
  checked against that, not against one inferred from the next id.
