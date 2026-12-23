- Fixed Unix publication: the credential is written to a private temporary file and
  hard-linked to its final name, so the final name never holds an unfinished file and
  racing root creators no longer fail with insecure permissions. A mode-`000` file left
  by an earlier version is now reported at once as
  `CredentialFileError::IncompletePublication` and never removed automatically. The
  Unix busy-retry sleep is gone, and the temporary-file capabilities are declared.
  A FIFO at the credential name is refused at once as `UnsafeFileType` instead of
  blocking startup (the open is now non-blocking). After linking, the creator checks
  that the final name is the file it wrote and fails closed if it is not.
