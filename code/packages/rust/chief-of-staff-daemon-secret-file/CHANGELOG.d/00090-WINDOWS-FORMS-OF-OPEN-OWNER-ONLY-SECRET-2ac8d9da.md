- **Windows forms** of `open_owner_only_secret`,
  `read_owner_only_secret_from` and `check_owner_only_directory` (D18S
  P2.8b-1); they refused there before. A key file passes the policy
  `read_owner_only_secret` already enforces (the user owns it; a protected
  DACL with exactly the user's allow ACE), opened through held ancestors,
  sharing read only, never through a reparse point; the broker checks it
  again on the inherited handle and reads exactly the key from offset 0. A
  secret directory passes if the user, SYSTEM or Administrators own it and
  every allow ACE names one of those three (CREATOR OWNER too,
  inherit-only). The current user is read from the token pseudo-handle, an
  access check a confined broker could otherwise fail. Native tests on
  windows-2025 for each, and their refusals.
