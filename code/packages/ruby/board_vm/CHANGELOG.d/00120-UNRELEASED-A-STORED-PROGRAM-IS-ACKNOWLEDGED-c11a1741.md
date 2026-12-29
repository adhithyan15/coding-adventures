## Unreleased: a stored program is acknowledged

### Fixed

- `store_program` accepts the board's reply. It has no body, so it decodes as
  kind `raw`, and was discarded as a reply to something else; the call then
  failed against a real board (#24275). Replies are now told apart by message
  type, as in the Python SDK.
