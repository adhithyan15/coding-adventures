# Changelog

## [Unreleased]

### Changed

- Port test suite from `minitest` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`test/test_affine2d.rb`).

## [0.1.0] - 2026-04-02

### Added
- Affine struct: identity, translate, rotate, rotate_around, scale, scale_uniform, skew_x, skew_y
- then (composition), apply_to_point, apply_to_vector
- determinant, invert (returns nil if singular), is_identity?, is_translation_only?, to_array
