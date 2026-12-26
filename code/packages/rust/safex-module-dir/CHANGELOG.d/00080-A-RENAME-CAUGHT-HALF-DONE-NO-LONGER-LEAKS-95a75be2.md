## A rename caught half done no longer leaks a hard-linked file

- **Security fix (CWE-367, CWE-62).** A writer in the directory who linked an
  outside file in under a module's name and renamed an ordinary file over it
  could get the outside file loaded: 1 to 14 loads in 4000 on Linux 6.18
  (ext4), found by `swapping_in_a_hard_link_cannot_leak`. The kernel takes the
  replaced file's link count down before it switches the name, and both of the
  loader's looks (handle, then name) fitted into that gap, where the outside
  file has "one name" and the module's name still means it.
- The loader now reads the module's directory between the looks. On Linux
  6.18 with ext4 a read was observed to need the lock the kernel holds for the
  whole rename, so it returns only when the name has been switched. After a
  second such read it asks the handle again and refuses a file with a second
  name, no name, or a moved change time, which catches a file linked in again
  between the looks. On Linux the read is one `getdents64` on the handle
  already held, into a buffer on the stack. The buffer (8192 bytes) holds an
  entry with a name of up to 4095 bytes; a longer one is refused, and keeps
  being refused on the root's handle, which fails closed.
- **Measured** (isolated release runs, 30,000 loads each, two writers: one
  renames over the name, one unlinks and links it again):

  | Loader | rename over | link again | deterministic tests |
  |--------|-------------|------------|---------------------|
  | as shipped | 0 of 40 runs fail, 0 outside reads | 0 of 40, 0 | pass |
  | first directory read removed | 20 of 20 fail, 734 | 20 of 20, 400 | 3 fail |
  | (the same, a reviewer's separate run) | 18 of 20 fail | 18 of 20 fail | |
  | second directory read removed | 0 of 20 fail | 0 of 20 | 3 fail |
  | first look judged twice (stale last look) | 0 of 20 fail | 0 of 20 | 1 fails |
  | both directory reads removed | 20 of 20 fail, 586 | 20 of 20, 363 | 3 fail |

  So the race tests are the canary for the first read only, and a likely
  one, not a certain one: about nine runs in ten or more, by machine. Run
  them many times. The second read
  and the freshness of the last look are **argued, not measured**: no race run
  ever hit those windows. They are held by `a_load_takes_its_looks_in_order`,
  `a_load_judges_the_answer_of_each_look` and `a_look_that_fails_ends_the_load`,
  which stand in for the system's answers through a narrow injected interface
  (`Looks`) and fail every time.
- **No wider authority.** Reading the directory uses a permission the loader
  already needed, since every directory on the way was already opened for
  reading. Only the declared capability is new: `required_capabilities.json`
  adds `fs`/`list` for the two bounded, discarded directory reads. A
  system-call filter (seccomp) must now allow `getdents64`.
- **What is not claimed.** The lock relation is observed behaviour of Linux
  6.18 with ext4, a kernel detail and not an interface; upstream has worked on
  relaxing it. Rerun `swapping_in_a_hard_link_cannot_leak` alone, in release
  mode, many times, after a change of kernel or file system. xfs, btrfs, tmpfs
  and overlayfs are untested, as are other kernels. The change-time look needs
  finely stamped times (Linux 6.13 or later on the common file systems), and
  the link count and the time are not updated as one. The README, the crate
  documentation and SAFEX23 §7.3 now say that the hard-link refusals are
  friction against a concurrent writer and not a proof, and keep the rule that
  no untrusted party may write below the root.
- Tests: the looks are judged by one function, `one_name`, tested with a
  passing control and each refusal on its own; `settle` has its own test; each
  race test runs at least 30,000 loads (4000 before, at which a loader without
  the first read passed about one run in five) and has a control showing that
  the same race does return the outside file from a loader that trusts hard
  links.
