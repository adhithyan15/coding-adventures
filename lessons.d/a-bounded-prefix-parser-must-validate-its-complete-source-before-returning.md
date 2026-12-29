---
category: Testing & coverage
---

# A bounded prefix parser must validate its complete source before returning

A bounded parser used its requested output prefix to bound validation too. It
checked field widths for every record, but skipped timestamps and numeric cells
in the suffix before returning the retained rows. A verified or bounded source
can still require complete-record validation; output bounds do not imply that
suffix validation is unnecessary. Validate all relevant source cells and
sequence constraints while constructing records only for the requested prefix,
and test a valid prefix paired with malformed suffix values and timestamps.
