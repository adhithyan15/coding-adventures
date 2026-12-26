- `check_owner_only_directory` (D18S P2.6d-3): a no-follow walk to a
  directory owned by the effective user with nothing granted to group or
  others. The launcher runs it on every directory holding secrets before
  each broker launch.
