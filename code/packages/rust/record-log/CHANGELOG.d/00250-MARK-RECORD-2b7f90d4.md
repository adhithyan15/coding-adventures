### Fixed

- One flipped bit in the header of a salvage marker made it look like an
  interrupted segment creation; `open` erased it and the log read as clean and
  unsalvaged. Salvage now follows the flagged header with a mark record, so a
  damaged header is `Corrupt`; `open` writes the record if a salvage died first.
- Sequence numbers were issued again after salvage and after an abandoned
  compaction. The mark record carries the highest number forward.

### Changed

- New record kind 4 (mark, empty, never replayed). A segment must now hold the
  header, a mark record and one record of `max_record` bytes, so the largest
  accepted `max_record` is 24 bytes (rounded to the write unit) smaller.
