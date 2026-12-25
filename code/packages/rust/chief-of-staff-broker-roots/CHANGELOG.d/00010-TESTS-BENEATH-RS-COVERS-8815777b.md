- `tests/beneath.rs` covers:
  - symlink escapes, absolute and relative, through a directory, and to
    `/proc`;
  - a symlink that stays inside the root;
  - `..` and absolute names;
  - a missing file, which is not created;
  - a directory;
  - a hard link to a file outside the root;
  - a FIFO, under a deadline;
  - the handle's access, close-on-exec and blocking flags;
  - root overlap in both directions, through symlinks, with a
    not-yet-existing vault path, with a relative one, with a `..` the
    proof cannot resolve, and under an unsearchable directory (run as
    non-root);
  - (unit) a root opened through a parent swapped for a symlink is caught
    by the descriptor-path check;
  - a sibling that only shares a name prefix with the root.
