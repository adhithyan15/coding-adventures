## What the hard-link check does and does not show

- Corrects the earlier entry "The hard-link check cannot be raced", which
  claimed more than holds. What is checked: the name has the same device and
  inode as the open handle, and `nlink == 1`, at load time.
- Documented, and pinned by a test: an outside file whose original name is
  later removed or replaced (atomic save, deletion, log rotation) becomes
  loadable through a link made earlier. The loader cannot detect this. No
  behaviour changes.
