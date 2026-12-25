- **`Direct` read grants** (D18S P2.8c). A `Direct` `fs:read` of one
  exact file is an allow ACE for the agent's AppContainer SID: read
  rights, never execute, not inheritable.
  - It is added before the agent is created, through a handle reopened
    from the held one, under the image ACE's lock.
  - Every entry naming the SID is removed once the agent has exited
    (`ConfinedChild`'s drop) or the spawn failed. Removal comes before the
    one-instance claim is released, so a new instance's entry is never
    taken back.
  - Each grant is checked when the confinement is prepared:
    - `open_trusted_file`: a regular file, not a reparse point, under the
      executable's owner and access-list rule;
    - the path is exactly the file's final path;
    - it is not the agent's own image, compared by volume serial and file
      index, so a hard link to the image is refused too.
  - The file is held from then until the agent has exited, sharing read
    and write but not delete, so its path keeps naming it.
  - After each entry is written, the file is checked again with
    `check_trusted_file`. Writing a list back re-applies its directory's
    inheritable entries, which the check at preparation never saw. A file
    someone else may now write refuses the launch, and the grant is taken
    back (security review).
  - `direct_read_grants(plan)` lists the grants.
  - `ConfinementError::Grant` reports a refused file.
  - New native tests in `tests/confinement.rs`:
    - a granted file is readable and its neighbour is not;
    - the grant is gone after the agent exits;
    - each of these is refused: a missing file, a directory, a junction,
      a non-canonical spelling, the image or a hard link to it, and a
      file Everyone may write.
