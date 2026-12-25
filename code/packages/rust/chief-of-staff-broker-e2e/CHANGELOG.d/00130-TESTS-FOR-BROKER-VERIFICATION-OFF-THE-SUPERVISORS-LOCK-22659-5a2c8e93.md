- Tests for verifying the broker off the supervisor's lock (#22659): a
  stalled hash holds neither other calls nor `stop`, a launch cancelled late
  leaves no process, and a binary swapped or modified after verification, or
  an open key directory, never runs an unverified broker.
