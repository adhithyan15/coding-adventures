### Changed

- A transport without `#transact` raises `TransportError` before anything is
  written. One with only `#write` used to report success for every call, with
  no reply from any board. To build frames without a board, use
  `Native::Session`.
