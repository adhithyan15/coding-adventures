- A refused abandon no longer leaves a channel stuck until restart (#22151).
  - `LeftOpen` and `CallbackServer::give_back`: the daemon abandons what a
    finished request left pending, matched by the message id it minted, and
    keeps trying while storage refuses. This includes a reservation whose
    write landed but reported an error.
  - Once a request has asked to abandon, it can no longer commit, even if the
    abandon was refused. Before, a `CommitAppend` was still admitted.
  - `LeftOpen` is grouped by channel, read once per channel in each pass,
    and capped at `MAX_LEFT_OPEN_PER_CHANNEL` (64), oldest dropped first.
