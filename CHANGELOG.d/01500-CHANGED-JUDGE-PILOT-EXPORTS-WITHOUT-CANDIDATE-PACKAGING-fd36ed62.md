### [Changed] Judge pilot exports without candidate packaging

- Replace judge-side Cargo packaging with a trusted-main isolated Python entry for the closed wasm-leb128 export profile. Bind inspected artifact bytes to the expected raw Git source without evaluating candidate package-manager configuration.
- Refuse unsupported Rust profiles and malformed or drifting inputs; emit correspondence only. Capability qualification remains unavailable, and publisher credential isolation and exact approved-byte upload remain separate requirements.
