# Changelog

## Unreleased

- ADL-001a: add the corpus for the `profile algorithm` header (W0801 to W0805)
  and the `realizes` binding schema (W0806, W0807): positive and negative
  document cases and binding cases.
- VER04w slice 2 (#20810): add `bind-neg-model-module-is-hardware-profile.bindings`
  (and its model file): a `profile hardware` model module is refused by
  `validate_realizations` with W0809 (lane `realizes-binding`); a pure one is W0806. The runner reads
  the `# model-profile: hardware` directive and loads that module through the
  hardware entry points.
