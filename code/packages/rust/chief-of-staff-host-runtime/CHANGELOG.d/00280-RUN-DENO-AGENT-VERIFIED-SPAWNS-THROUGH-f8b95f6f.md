- `run_deno_agent_verified` spawns through
  `chief_of_staff_spawn_isolation::spawn`, under the process-wide spawn
  lock (D18S P2.8b-1/2). It was the one std spawn site left outside the
  lock: on Windows its child would inherit any handle that was
  inheritable at that moment, a broker's keys included. Found by the
  P2.8b-2 security review.

