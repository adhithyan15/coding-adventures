## Unreleased

- `WindowsBrowserHost::new` and `new_reporting` now take a function that opens
  the bookmark store. Only the exported C ABI reads the environment to find the
  user's bookmark file, and no test reads it.
