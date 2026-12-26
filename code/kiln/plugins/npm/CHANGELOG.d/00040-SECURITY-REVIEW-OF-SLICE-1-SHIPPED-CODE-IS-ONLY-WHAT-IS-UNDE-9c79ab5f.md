- Security review of slice 1: shipped code is only what is under `src/` and is
  measured; configurations, manifests and lockfiles are read with exact keys;
  compiler options are an allow list; the install takes only the locked
  registry; sibling numbering in reports is linear.
