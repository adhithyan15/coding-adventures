## Unreleased: only PUC Lua is supported

- Documented that LuaJIT is not supported: its foreign-exception unwinding
  aborts the `catch_unwind` around each function.
- The panic payload is forgotten, not dropped.
