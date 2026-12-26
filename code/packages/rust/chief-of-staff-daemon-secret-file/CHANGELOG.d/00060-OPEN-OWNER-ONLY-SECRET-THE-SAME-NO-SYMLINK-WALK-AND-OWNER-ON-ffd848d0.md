- `open_owner_only_secret`: the same no-symlink walk and owner-only checks as
  `read_owner_only_secret`, without reading (D18S P2.6d). The supervisor
  passes the descriptor to the one broker that needs the key.
