- Harden `refresh-diagrams.ts`: 30 s spawn timeout, `$MERMAID_TO_DIAGRAM_IR` must
  be an absolute path to an existing file (no PATH lookup), 64 KiB fence cap, corrupt
  cached envelopes reported as STALE instead of thrown, and cached and written
  envelopes validated with the renderer's `readEnvelope`.
