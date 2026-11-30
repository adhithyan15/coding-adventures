# Changelog

## 0.1.0

- Add strict canonical P-256 field conversion and modular add/subtract over a
  private four-limb representation, reusing the existing limb arithmetic
  helpers.
- Replay the independent F04b boundary, sampled, and codec receipts through
  public exports with separate candidate-output mutation controls.
- Run the F04b oracle from Unix and Windows BUILD wrappers and scope Linux
  Tarpaulin coverage to this package's source.
