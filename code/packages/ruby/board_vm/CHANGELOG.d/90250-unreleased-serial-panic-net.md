## Unreleased: a panic in the serial entry points raises (#24263)

- `Native::SerialLink` and `Native.assemble` raise
  `RuntimeError("native_panic: ...")` instead of aborting the process, and
  the link reads as closed.
