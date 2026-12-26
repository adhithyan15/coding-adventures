## Unreleased — a compiled handler may decline a call

- Add `VMError::CompiledHandlerDeclined`: a compiled handler returns it before
  running anything, and `call` then interprets that call. It is not a failure
  and never reaches a program.
