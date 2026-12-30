## EXACT U8 MEANS ON CPU

- Accumulate byte-valued groups exactly and divide by their full cardinality before producing a U8 mean. Handle empty groups and retain the existing U8 sum and maximum folds (#20853).
