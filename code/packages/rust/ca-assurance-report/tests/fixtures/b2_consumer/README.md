# B2 report-consumer snapshots

These are byte-for-byte snapshots of manifests written by the real B2 Warrant
integration targets. The report tests copy each snapshot into the repository
layout, compare its source, spec, raw bindings, and capability-module inputs
with the checked-in Warrant fixture inputs, verify the captured pins, and call
the public `Evidence::load` and report-facing role-summary APIs. They do not
invoke a second writer or treat a diagnostic failure as proof or subject
strength.

The producer commands, run from `code/packages/rust`, were:

```sh
cargo test --release --locked -p coding_adventures_warrant_grammar --test b2_roles_evidence
cargo test --release --locked -p coding_adventures_warrant_grammar --test b2_init_only_evidence
cargo test --release --locked -p coding_adventures_warrant_grammar --test b2_post_only_evidence
cargo run --release --locked -p coding_adventures_ca_capability_analyzer -- --dir "$package_dir" --emit-cert "$package_dir/effect_certificate.json"
cargo run --release --locked -p coding_adventures_ca_capability_analyzer -- --dir "$package_dir" --verify-cert "$package_dir/effect_certificate.json"
```

The generated package roots were `/tmp/vos-b2_roles_diagnostic-validated-6c518d993f`,
`/tmp/vos-b2_init_only-validated-131619a279`, and
`/tmp/vos-b2_post_only-validated-b2723b482b`. The analyzer emitted and verified
the stored E0 certificate for each package. The raw assumptions catalogue is
shared across these snapshots; each package has its own source, profile, effect
certificate, binding file, and actual writer manifests.

| snapshot | test-manifest SHA-256 | framed source pin | spec/raw-byte SHA-256 | bindings SHA-256 |
|---|---|---|---|---|
| `roles_diagnostic` (`b2_roles_subject`) | `6c518d993f652eabc251b56e61bee1c4ff73b09cb6cc15d335f6141280da2105` | `9eb8db6181cb3ac7aed2c00fc61fa8761d391fe05f3043bb4284c4be0c0880af` | `0ab707578e8045ffd8ca5cdeecb10e95b42012581ae3c69b0afc1bb9a1ede6d2` | `f674396d8bb016d4ecfdf35c89cda4f5d79a30b96d825dced539a8c5aed2b4ba` |
| `init_only` (`b2_init_only_subject`) | `131619a279a1fe511aa8764704e5278a7deb478038f1c434860b3e1c7fd619aa` | `0d54931a5b640099677e66bb2ed9951bc9213550ec6aed86d96a0d75dbb7973a` | `8e5d7b1bd06b808d858fe2e4ab15a132036addcde538f51344030b1d62b1ca4b` | `3a50ae8f5d508e1e28f732167ca0273778c7aca52eaa6c3549314b4c0ceecd41` |
| `post_only` (`b2_post_only_subject`) | `b2723b482bcd9a48b301de11233927bf94e9f203b34bb21a621fc0768f99541e` | `fbe575ae1a71e538feeb40d31176bacf4698aa1bffdbd42a0d2111c27a0e183f` | `ef924a0d006c058c2cf99597e537f2b44baac99999d702593ca72042a18ee2b2` | `99a5a0a55441e743286c3a48a1918de7c447399c3914098bbd98d34830666892` |
| `verified_positive` (`b2_positive`) | `47614096baf33b5e37dd27275397be37efc29797339d0812813adc0b160a46f9` | `46ebfb4340146a2a57c66fb8b7728423995ceae89a13c9c4e2069d1776bbfa58` | `71bb03e777d511a0692701e1cad9d1eff871a20503fce41965093f3f6368183d` | `7b145e60baae0e7de868d91e0909ba6f36f35312768db27786040b6ca8f2494f` |

The diagnostic bundle preserves a failed closure observation (`violated = 1`)
and an unavailable closure evaluation (`unevaluable = 1`) on failed parent
tests; its derived closure summary is `open`. The init-only bundle has no
postcondition or resource bounds, yet its selected named initializer witness
is `evidenced` with no closure summary. The post-only bundle demonstrates that
an unroled operation stays out of the role roster. None of these snapshots is
a compiled-verification or implementation-correctness claim.

The `verified_positive` bundle also contains the actual generated report and
all sidecars. Its baseline `Evidence::load` and `verify_evidence` both pass
before the test mutates a public role observation to exercise the consistency
guard. Its CLI outcome remains report-only with eight unverified static
attestations; the default check refuses them. See its local README for the
recorded pins and the distinction between report diagnostics and proof
strength.
