- Security (#23004): the daemon now takes an exclusive, non-blocking OS lock on
  `<state_dir>/daemon.lock` before it writes or launches anything, and holds it
  until it exits. A second daemon on the same state directory refuses to start
  and names the directory. Two daemons could otherwise both pass `storage-fs`
  conditional writes and launch two brokers for one agent.
