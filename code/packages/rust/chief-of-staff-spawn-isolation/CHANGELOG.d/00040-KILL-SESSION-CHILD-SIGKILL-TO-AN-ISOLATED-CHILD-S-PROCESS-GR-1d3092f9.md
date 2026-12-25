- `kill_session(&Child)`: `SIGKILL` to an isolated child's process group.
  An isolated child leads its own session, so this ends whatever it left
  behind as well (D18S S-K5; #13980 P2.6b). On Windows it does nothing.
  A test checks that a grandchild holding the child's stdout dies with it.
