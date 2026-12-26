- A refused `AbandonAppend` is no longer ignored (#22151).
  - The publish now answers `Unavailable` ("try again") when the daemon
    refuses to take the reservation back, whatever failed first. The daemon
    clears it; the broker neither retries nor exits.
