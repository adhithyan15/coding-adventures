- Add `abandon_pending_at(sequence)` (D18S P2.6d-1): abandons the pending
  append only if it is at that sequence, so a broker gives back the
  reservation it made, and no other.
