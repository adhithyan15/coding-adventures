- **`open_public_material`** (Unix): the no-follow walk for files others may
  read but not change. The file and every directory to it must be owned by the
  effective user or root and not group or other writable (a sticky directory
  above the immediate parent excepted) (#22132).
