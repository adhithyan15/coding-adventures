## Write portable Go dropout masks

- Fill caller-owned keep bytes from absolute SplitMix64 draw indices.
- Refuse invalid thresholds and overflowing cursors before writing any byte.
