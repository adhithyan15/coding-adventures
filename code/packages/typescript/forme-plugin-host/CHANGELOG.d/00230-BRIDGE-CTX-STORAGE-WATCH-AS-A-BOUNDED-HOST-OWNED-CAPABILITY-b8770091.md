- Bridge `ctx.storage.watch` as a bounded host-owned capability stream instead
  of a materialized response. The runner explicitly starts and cancels each
  handle, and run cancellation, completion, disposal, or protocol failure
  closes every outstanding watcher.
