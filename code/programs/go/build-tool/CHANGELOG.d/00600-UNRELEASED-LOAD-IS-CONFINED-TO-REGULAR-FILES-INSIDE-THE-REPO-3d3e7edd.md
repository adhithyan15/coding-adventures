## Unreleased - load() is confined to regular files inside the repository

- `load()` opens files through `os.Root`, so a symlink cannot leave the
  repository; it refuses devices, FIFOs and directories, and reads at most the
  source size limit.
- A panic in the Starlark front end stops the build instead of reading the
  file as shell.

