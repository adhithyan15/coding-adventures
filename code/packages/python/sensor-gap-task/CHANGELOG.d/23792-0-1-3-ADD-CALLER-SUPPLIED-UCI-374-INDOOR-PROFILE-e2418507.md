## 0.1.3 — add caller-supplied UCI 374 indoor profile

- Added a pure bytes loader for the pinned UCI 374 `energydata_complete.csv`
  member. It verifies full-member identity before parsing, retains the first
  8,640 indoor rows as binary64 values, excludes T6/RH_6 and non-indoor columns
  from sensor features, records unknown timezone metadata, and reuses the
  existing chronological split and purge contract.
- Kept the original fixture CSV parser unchanged. No raw dataset bytes or
  trained model are included.
