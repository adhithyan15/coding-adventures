- Bound Mermaid cache reads.

  `refresh-diagrams.ts` rejects oversized cache envelopes from the opened file
  descriptor before reading, then reads in bounded chunks with a one-byte overflow
  sentinel and verifies the final size. Tests cover an oversized file without a
  read and a file that grows during reading.
