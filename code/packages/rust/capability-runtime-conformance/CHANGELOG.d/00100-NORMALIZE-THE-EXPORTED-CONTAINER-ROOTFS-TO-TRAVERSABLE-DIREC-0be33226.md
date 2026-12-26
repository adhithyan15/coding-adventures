- Normalize the exported container rootfs to traversable directories (0755)
  and read/execute-only payloads (0555). A restrictive host umask or a 0700
  source executable previously prevented uid 65534 from starting the test.
  Reject symlinks and special files; preserve source bytes and permissions,
  the private 0700 host staging parent, and all sandbox restrictions.
