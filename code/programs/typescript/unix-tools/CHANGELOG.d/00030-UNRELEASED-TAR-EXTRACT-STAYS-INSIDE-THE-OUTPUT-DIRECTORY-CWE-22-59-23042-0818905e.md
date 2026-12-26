## Unreleased — tar extract stays inside the output directory (CWE-22/59, #23042)

- Security: `tar -x` wrote wherever the archive told it to. An entry named
  `../x` landed outside the output directory, and symbolic links already in
  that directory were followed.
- Every selected entry is now checked before anything is written. Absolute
  names, `..` segments, backslashes, drive letters and NUL bytes are refused,
  as is writing through an existing symbolic link.
- Behaviour change: hard link and symbolic link entries are refused. They used
  to be written as empty regular files.
- The rules are in `src/tar-safety.ts`. `BUILD` now runs the tar tests.

