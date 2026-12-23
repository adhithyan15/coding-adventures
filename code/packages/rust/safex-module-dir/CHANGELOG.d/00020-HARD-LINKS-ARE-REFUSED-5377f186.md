## Hard links are refused

- A module file with more than one name is `LoadError::HardLinked`: one of its
  names could be outside the root, and a diagnostic would have shown the file's
  first line. `DirectoryLoader::allowing_hard_links` opts out. A file system
  mounted under the root, bind mounts included, is still followed into.
