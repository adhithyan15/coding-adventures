## Write absolute-offset dropout masks

- Fill caller-owned keep bytes with SplitMix64 draws from an absolute cursor.
- Refuse invalid thresholds and cursor overflow before writing any byte.
