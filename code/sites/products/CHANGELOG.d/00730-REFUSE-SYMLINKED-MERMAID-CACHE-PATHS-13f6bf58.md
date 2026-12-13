- Refuse symlinked Mermaid cache paths.

  `refresh-diagrams.ts` now checks cache ancestors and target entries before reading,
  creates missing directories one at a time, and uses exclusive creation (plus
  `O_NOFOLLOW` where supported) for new envelopes. Tests prove a symlinked cache directory and dangling
  hash-named target cannot write through to an outside sentinel. These path-based
  checks do not claim protection from concurrent ancestor replacement.
