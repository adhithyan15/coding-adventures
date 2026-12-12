### Fixed

- BVMS-57: keep protocol-only CRC evidence test modules out of the IR build
  front and IR direct-input hash while preserving shared helper inputs. Pin
  active commands in both platform recipes and direct selector/package-hash
  behavior for protocol sources, manifests, CRC tests, and shared helpers.
