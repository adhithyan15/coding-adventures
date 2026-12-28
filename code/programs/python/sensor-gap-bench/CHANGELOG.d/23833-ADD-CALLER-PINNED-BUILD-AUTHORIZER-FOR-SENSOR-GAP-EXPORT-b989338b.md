## ADD CALLER-PINNED BUILD AUTHORIZER FOR SENSOR-GAP EXPORT

Add a small authorizer wrapper that compares exact caller-supplied source and
wheel SHA-256 pins with the export metadata claims before consulting an
injected permission callback. Malformed or mismatched claims deny without
calling permission. The wrapper does not inspect files or establish where the
caller obtained its pins.
