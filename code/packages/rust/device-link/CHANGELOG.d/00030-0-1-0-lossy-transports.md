### Changed

- `PacketStream::new` refuses a `Delivery::Unacked` link, handing it back as
  `LossyTransport`; `PacketStream::new_lossy` is the explicit choice
  (DIO02 rule 3).
