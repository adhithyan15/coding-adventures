- **Bricks in the hardware evidence reader (ING05 K1b).** `hardware_receipts` reads the brick trailer
  words (`brick <name> v<N> params <p> contract <sha256|->`, after `kind bounded cites`), the
  `brick-claim` line and the `brick-cite` line, with code written separately from `hw-proof`'s
  (`parse_receipt_full`, `parse_brick_claim`, `parse_brick_cite`); `parse_receipt` still returns the
  rows only and refuses a receipt that holds brick lines instead of dropping them. The trailer `kind`
  is now checked against the known kinds (and `block`, for brick rows only).
  **Manifest-chip rule amended:** a pinned receipt of chip token `brick` is admitted only when a
  `brick-cite` of the chip's own receipts reaches it, and only the rows the citations rely on enter the
  manifest; each claim is re-derived (`claim-sha` recomputed, required obligations checked, module
  digest compared). **Pinned and re-run (VER18 8.8.1):** the manifest has an optional `brick_cites`
  array whose entries are labelled `pinned` or `re-run`; `HwReport::brick_cites` and `render` show
  both, with the rung of the weakest relied row. A manifest without `brick_cites` (the Ingot-4 ones)
  is read and printed exactly as before. New `tests/test_brick_cites.rs` and the fixture
  `tests/fixtures/brick_cite/` (written by `hw-proof`; a shared damage corpus checks that both parsers
  accept exactly the same lines). `test_hardware.rs` expects 12 proposed ids (three added for ING05).
  `effect_certificate.json` regenerated (only `source_digest`).

