### [Changed] Judge pilot exports without candidate packaging

- Replace judge-side Cargo packaging with a trusted-main isolated Python entry for the closed wasm-leb128 export profile. Bind inspected artifact bytes to the expected raw Git source without evaluating candidate package-manager configuration.
- Refuse unsupported Rust profiles and malformed or drifting inputs; emit correspondence only. Capability qualification remains unavailable, and publisher credential isolation and exact approved-byte upload remain separate requirements.
- Keep judge workflow controls and their transitive fixtures standard-library-only. Assert the supported literal job/step layout and trust wiring with harmless mutations; verify the full VER35 suite with site packages disabled instead of relying on undeclared PyYAML.
