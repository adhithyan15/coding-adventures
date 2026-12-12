# Changelog

## Unreleased

- Add bounded in-memory SSTable assembly from an ordered pull source, including
  data blocks, trailers, a filter-free empty metaindex, index, and footer.
- Preserve all versions/tombstones and withhold partial bytes on every refusal.
