---
category: CI & GitHub Actions
---

# Cargo executable names are not always package names

The MYCIN workflow used `cargo build -p adj-lang-cli -p adj-verify`, but
`adj-verify` is a second binary target inside the `adj-lang-cli` package. Cargo
rejected the nonexistent package before running any tests. Select the package
once and pass `--bin adj-lang-cli --bin adj-verify`; check target ownership in
Cargo metadata before publishing a new CI build command. Preserve saved replay
binary epochs while validating workflow changes in a separate target directory.
