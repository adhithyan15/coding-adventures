- `StdioAgentSession::spawn` isolates the agent's descriptors (D18S S-I2,
  S-I3; #13980 P2.2). stderr is `/dev/null`, where it used to be inherited.
  On Unix, nothing above fd 2 is inherited, the agent gets its own session,
  and a terminal on a standard descriptor refuses the spawn.

## [0.1.0] - 2026-08-03

