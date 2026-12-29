### Changed (BVM22a step 3.1c)

- The descriptor table follows the set's `led_matrix` bit, so a set without it no longer offers `led_matrix.frame`. `TargetDescriptor.capabilities` is now `features: FeatureSet`, and `BoardHal::FEATURES` replaces the inherent `CAPABILITIES`.
