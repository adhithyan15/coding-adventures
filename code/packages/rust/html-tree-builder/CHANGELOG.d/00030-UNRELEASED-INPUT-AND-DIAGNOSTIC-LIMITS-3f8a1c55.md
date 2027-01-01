## Unreleased input and diagnostic limits

### Added

- `TreeBuilderLimits { max_input_bytes, max_diagnostics }`, as
  `TreeBuilderOptions::limits` (#23707). An over-long source is refused with
  `ParseError::InputTooLarge` before it is parsed; 64 MiB of decoded UTF-8 by
  default.
- `lexer_diagnostics_dropped` and `tree_diagnostics_dropped` on `ParseOutput`
  and `FragmentOutput`, and `TreeBuilder::set_max_diagnostics` and
  `diagnostics_dropped`.

### Changed

- **Breaking:** `TreeBuilderOptions`, `ParseOutput`, `FragmentOutput` and
  `ParseError` have new fields or variants.
- At most 4,096 diagnostics of each kind are stored.
