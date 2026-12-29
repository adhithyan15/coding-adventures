## Hardened decoders

- The JPEG adapter calls `decode_jpeg_detailed` and reports a `truncated` or
  `corrupt` warning as damage, so `ingest` refuses such a file and the oracle
  no longer sees a silent accept. It was hardcoded to `false`.
- The JPEG and GIF adapters pass the gallery's pixel limit to the decoder,
  never more than 2^26 pixels.
- `known.tsv` loses all 142 rows. The 132 JPEG rows are fixed by pull request
  23315. The 10 GIF rows were already fixed by pull request 23304, which merged
  before the list did, so they had been failing the acceptance test as stale.
- The acceptance test's red half is now the JPEG adapter with the damage flag
  dropped, which the prefix check must catch.
