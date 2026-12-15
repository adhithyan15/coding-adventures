# Compiled weakness registry input

The Go build tool now registers `code/specs/data/weakness-registry-v1.json` as a repository source input for `rust/ca-assurance-report`. Changes to the registry affect package selection, source hashing, and Kiln export. The input is required and missing data fails closed.
