## 2026-12-25 (patched vite pin, GHSA-p4f5-76q4-ffq7)

- Emitted projects pin `vite` 7.3.8 instead of 7.3.7. GHSA-p4f5-76q4-ffq7
  (critical) allows remote code execution through a Vite dev server that is
  exposed to the network; 7.3.8 is the patched release on the 7.x line. Its
  dependency list is identical to 7.3.7's.

