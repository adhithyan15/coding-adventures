- Package-agnostic generation (second package: `rust/gf256`). New
  `generate_package_report(package, version, commit, registry, evidence,
  profile)`; `generate_ct_compare_report` is now a thin wrapper and ct-compare's
  checked-in report is unchanged. `--generate` takes the package id and version
  from the package directory (`rust/<dir>`, `Cargo.toml`) and a `--profile
  comparison|field-arithmetic` that selects which true sentence the three static
  attestation rows (CWE-326/327/407) carry.
