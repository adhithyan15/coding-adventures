## Align evidence drift checks

- Check the committed GF256 and ct-compare evidence harnesses through
  the same regeneration driver as package BUILD. Pin the spec and harness
  paths so the tests still verify the fixtures Cargo compiles. Both entry
  points share the temporary CI-S16 panic-hook rule.
