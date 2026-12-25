- Keep iterator and process cleanup bounded when upstream `return()` throws or
  an abandoned-stream cancellation write stalls on plugin stdin.
