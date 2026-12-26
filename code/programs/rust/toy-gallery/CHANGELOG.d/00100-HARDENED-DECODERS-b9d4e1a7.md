## 2026-12-26: hardened decoders

- The JPEG adapter calls `decode_jpeg_detailed` and reports a `truncated` or
  `corrupt` warning as damage, so `ingest` refuses such a file and the oracle
  no longer sees a silent accept. It was hardcoded to `false`.
- The JPEG and GIF adapters pass the gallery's pixel limit to the decoder.
  Before, a sweep that admits 64 million pixels was still refused at 16 million.
- `known.tsv` loses all 142 rows (132 JPEG, pull request 23315; 10 GIF, pull
  request 23304). The committed corpus passes with none.
- The acceptance test's red half is now the JPEG adapter with the damage flag
  dropped, which the prefix check must catch.
