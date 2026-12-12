## Unreleased — select Kiln acceptance for its extracted action-key dependency

- Add `go/action-key` and its package directory to the existing explicit
  `kiln-sandbox` gate, so changes to the extracted key implementation retain
  Kiln's native acceptance coverage through either affected-package or direct
  path selection.
- Add focused selector tests for the package and its source/module/build inputs,
  including sibling and other-language controls that keep selection scoped.
  Go dependency discovery and sparse closure continue to use the existing
  resolver without another registry or source-hashing rule.
