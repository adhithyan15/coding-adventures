# Changelog

## 0.1.0

- Add strict canonical P-256 field conversion and modular add/subtract over a
  private four-limb representation, reusing the existing limb arithmetic
  helpers.
- Add canonical modular multiplication using full-limb MAC schoolbook rows
  and the F04d 512-step remainder recurrence; product and reducer stay private.
- Replay the independent F04b boundary, sampled, and codec receipts through
  public exports with separate candidate-output mutation controls.
- Replay the independent F04e multiply receipts through the public `mul`
  method and check reached product/reducer mutation witnesses.
- Run the F04b and F04e oracles from Unix and Windows BUILD wrappers and scope
  Linux Tarpaulin coverage to this package's source.
