## Before first publication: review fixes

- A radio that will not leave, or a stack that will not release its address,
  refuses the request instead of reading as success.
- Replacing the radio answers whatever was in progress; a committed restore is
  retried on the new one.
- Deadlines are judged before events, a candidate's whole join is bounded, and
  only a port expected to speak may block.
- `recheck` and `Rechecked` test a joined network again before a commit.
- A refused request leaves a waiting restore and a running join as they were.
- A scan no longer restarts a waiting restore's back-off.
- An address port that cannot be read fails a recheck instead of passing it.
