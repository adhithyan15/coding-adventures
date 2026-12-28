- Fix an unhandled `ERR_STREAM_PREMATURE_CLOSE` rejection (a Windows CI flake
  that failed the whole Vitest run). The detached plugin-stderr reader now
  treats the premature close caused by session disposal, such as retiring a
  stream session after early abandonment, as expected teardown; any other
  stderr failure is routed into the fail-closed fatal path. Added a
  deterministic regression test that keeps stderr open until disposal.
