### Changed

- A protocol violation kills a `PacketStream`; recovery is a new link.

### Added

- `Identified` for `Box<L>` and `PacketStream<P>`, so both can be bound.
- `BoundConnector::pin_first`; docs on unbound connectors and keyed or salted
  fingerprints.
- The fake injects `Overclaim`, a receive longer than the buffer.
