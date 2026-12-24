- `start` no longer does a broker's disk work (#22659): the secret directory
  check, the key file opens, the hash of the broker binary and its exec now
  run on the broker's relay thread, so a slow disk no longer stalls every
  daemon API request and tick. A broker that cannot be started is therefore
  reported by a later `inspect` as `BrokerLaunch`, a launch failure, instead
  of by `start`, and `broker_process_id` is `None` until it has started.
  Ending a host whose broker has not started does not wait for it; the agent
  stays `BrokerBusy` until that launch finishes. The host's bootstrap timeout
  now also covers verifying the broker.
