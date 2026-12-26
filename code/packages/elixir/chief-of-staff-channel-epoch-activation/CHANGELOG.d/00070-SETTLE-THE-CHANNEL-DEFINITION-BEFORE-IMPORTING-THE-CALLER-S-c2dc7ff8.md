- Settle the channel definition before importing the caller's CMK, so a
  mismatched definition cannot claim an unclaimed custody slot and wedge the
  legitimate import at `conflicting_active_key`.
