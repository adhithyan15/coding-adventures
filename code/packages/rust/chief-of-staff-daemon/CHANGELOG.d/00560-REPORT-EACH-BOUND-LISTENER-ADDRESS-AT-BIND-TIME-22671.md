- Each listener's bound address is now written to standard error as soon as
  its socket is bound, as `<name> listening on <ip>:<port>` (D18), and a
  unit test pins the wording. With `port = 0` that line is how a supervisor
  learns the port. The smoke test now does this instead of reserving two ports
  and releasing them, which raced with other processes, and it kills its daemon
  if it panics. D18 notes that the line does not mean a graceful stop is ready
  yet (#22671).
