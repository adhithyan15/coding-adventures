### [Unreleased] `tar` believes a header only if it adds up (#24047)

#### Security

- `-t` and `-x` did not verify header checksums, so a corrupt or altered header
  was accepted.
- Base-256 numbers were read as octal. A wrong size moved every later header,
  so members appeared that GNU tar does not see, and others were hidden. They
  are now decoded, and a negative or unsafe value, or junk in an octal field,
  rejects the archive.
- A size on a link, device, directory or FIFO entry is refused: it made `-x`
  silently skip the member that followed.
- A size past the end of the archive, a lone zero block followed by data, and a
  partial header are refused.
- `-x` checks the whole archive before writing; `-t` stops at the bad header
  with exit 2.

#### Changed

- A modification time before 1970 is no longer extracted or listed.
- `-c` refuses a value that does not fit its octal field, where it used to cut
  the digits.
