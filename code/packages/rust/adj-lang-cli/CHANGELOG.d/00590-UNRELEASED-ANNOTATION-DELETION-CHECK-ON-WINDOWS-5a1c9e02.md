## [Unreleased] - annotation deletion check works on Windows

- The corpus check that deletes every annotation now removes each temporary
  tree's path in its escaped spellings too. On Windows, import errors quoted
  the path with doubled backslashes, so twelve programs that fail to import
  compared as different.
