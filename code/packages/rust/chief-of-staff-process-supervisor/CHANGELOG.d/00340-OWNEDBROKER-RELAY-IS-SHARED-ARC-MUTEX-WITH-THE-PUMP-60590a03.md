- `OwnedBroker::relay` is shared (`Arc<Mutex<_>>`) with the pump;
  `DispatchWorker::dispatch` is replaced by a sender the pump holds.

