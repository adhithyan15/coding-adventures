# Refuse browser storage targets (#24092)

- A `fs` `web-storage:` target is `Unsupported` instead of resolving as a
  relative path. Device categories were already refused; tests now pin it.
