---
category: Workspace & package metadata
---

# Capability generator recognition is not manifest schema validation

A Go capability generator recognized the `go` language and emitted valid Go, but a later taxonomy check rejected the manifest's `package` identity. Language recognition selects generated output; it does not validate the manifest against the repository JSON Schema. The program's module path and physical repository path also are not the schema's logical component identity.

Use the schema's `language/dirname` key in both production and test manifests, then run the schema/taxonomy validator directly. Keep the module and source directory unchanged, and record any separate analyzer limitation rather than changing identity to satisfy an unsupported analyzer.
