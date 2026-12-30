- Require `allowed_tools` at v3, so "calls no tools" is declared as `[]` rather
  than defaulted into, and reject the field on v1 and v2 manifests so a consumer
  trusting `version` cannot be told something false about the signed bytes.
