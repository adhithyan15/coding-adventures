- `BrokerRelay::stop` takes `&mut self` and waits, bounded, for the relay
  thread. If the thread is still running it keeps the handle, so the
  supervisor can ask again (P2.6d-2b).
