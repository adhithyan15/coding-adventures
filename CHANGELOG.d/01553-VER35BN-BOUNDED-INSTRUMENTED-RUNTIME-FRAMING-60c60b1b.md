### VER35bn bounded instrumented runtime framing

- Add a host-free decoder for fixed instrumented native framing with a separately bounded opaque profile stream.
- Preserve ordinary output aggregate limits, check encoded allocation bounds before decode, require exact canonical base64/framing/status and return immutable raw bytes for independent case validation.
- Add format/status/budget/privacy/no-host controls, docs and CI registration. Runtime/profile collection, LLVM processing, source/tool/image/executable binding and actual measurement remain separate and unqualified.
