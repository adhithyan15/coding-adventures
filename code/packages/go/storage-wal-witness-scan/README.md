# WAL witness scan

`ScanPages` scans a fixed-width reservation in physical order. Legacy records
and commit witnesses each consume one sequential LSN. A witness is accepted
only immediately after a matching legacy commit. The result preserves the
first vacancy or malformed page and requires every later page to be vacant.

Legacy scan error identities remain unchanged. The first page-size error is
hard; later width mismatches and occupied/damaged pages after the first tail
are hard refusals with a zero result. Entries own any legacy page images.
