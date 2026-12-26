## A rename caught half done no longer leaks a hard-linked file

- **Security fix (CWE-367, CWE-62).** A writer in the directory who linked an
  outside file in under a module's name and renamed an ordinary file over it
  could get the outside file loaded: 1 to 14 loads in 4000 on Linux 6.18
  (ext4), found by `swapping_in_a_hard_link_cannot_leak`. The kernel takes the
  replaced file's link count down before it switches the name, and both of the
  loader's looks (handle, then name) fitted into that gap, where the outside
  file has "one name" and the module's name still means it.
- The loader now reads the module's directory between the looks. On Linux a
  read needs the lock the kernel holds for the whole rename, so it returns only
  when the name has been switched. After a second such read it asks the handle
  again and refuses a file with a second name or a moved change time, which
  catches a file linked in again between the looks. Measured after the change:
  no outside read in over a million loads, for a writer that renames over the
  name and for one that unlinks and links it again; with the directory read
  removed, the test failed 16 runs in 20.
- **Changed requirement:** a directory that holds modules must be readable,
  not only searchable. `required_capabilities.json` declares the two bounded,
  discarded directory reads (`fs`/`list`).
- **What is not claimed.** This is measured on Linux (ext4) and argued from how
  Linux locks a rename. The change-time look needs finely stamped times (Linux
  6.13 or later on the common file systems), and the link count and the time
  are not updated as one. The README, the crate
  documentation and SAFEX23 §7.3 now say that the hard-link refusals are
  friction against a concurrent writer and not a proof, and keep the rule that
  no untrusted party may write below the root.
- Tests: the three looks are judged by one function, `one_name`, tested with a
  passing control and each refusal on its own; `settle` has its own test; the
  race test has a control showing that the same race does return the outside
  file from a loader that trusts hard links.
