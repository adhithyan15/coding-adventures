## Unreleased — tar extract stays inside the output directory (CWE-22/59, #23042)

- Security: `tar -x` wrote wherever the archive told it to. An entry named
  `../x` landed outside the output directory, and symbolic links already in
  that directory were followed.
- Every selected entry is now checked before anything is written. Absolute
  names, `..` segments, backslashes, drive letters and NUL bytes are refused,
  as is writing through an existing symbolic link.
- Behaviour change: only regular files and directories are extracted. Links,
  devices, FIFOs, GNU long-name and sparse headers, PAX headers and unknown
  types reject the archive; they used to be written as regular files.
- Existing files are unlinked and created afresh, so a planted hard link or
  FIFO is never opened.
- Behaviour change: `-c` stores symbolic links as links instead of following
  them into the archive (CWE-59). It fails on names or link targets that do not
  fit a header unchanged, instead of truncating them.
- Behaviour change: unimplemented options (`-r`, `-u`, `-z`, `-j`, `-J`, `-h`,
  `--exclude`, `--wildcards`) are refused instead of ignored. `--help` still
  prints help; `-h` no longer does.
- Extracted files are created with the archive's `0777` bits, less the umask.
- With `-p`, setuid, setgid and sticky bits are no longer applied, and the
  output directory's mode is never changed (CWE-732).
- Fixed: the command ignored its file operands, so `-c` wrote an empty archive
  and `-x` ignored filters. The same fault in other tools is #23043.
- The rules are in `src/tar-safety.ts`. `BUILD` now runs the tar tests.

