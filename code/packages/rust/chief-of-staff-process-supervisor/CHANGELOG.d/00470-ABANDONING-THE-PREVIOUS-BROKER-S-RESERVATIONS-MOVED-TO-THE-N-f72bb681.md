- Abandoning the previous broker's reservations moved to the new broker's
  relay thread, so a slow write no longer holds the lock. A failure is now a
  `BrokerLaunch` reported by `inspect`. The one-live-broker check also refuses
  a channel the new broker may write that an unfinished launch still holds.
  Binding resolution and the host spawn stay under the lock.
