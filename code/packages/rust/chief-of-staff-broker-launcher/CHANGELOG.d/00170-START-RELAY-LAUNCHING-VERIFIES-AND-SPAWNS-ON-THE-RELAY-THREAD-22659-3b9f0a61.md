- Breaking: `start_relay_pending` is replaced by `start_relay_launching`
  (#22659), which also runs the launch itself (`spawn`) on the relay thread
  and hands the process back through a `BrokerSlot`; ending the slot first
  cancels it. Adds `BrokerRelay::close`, which does not wait for the thread,
  and re-exports `ReadGate`.
