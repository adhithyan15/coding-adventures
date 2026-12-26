### Registry publish jobs hold a credential or build, never both

- `publish.yml`: Python and Ruby are split into read-only `build-*` jobs and
  `publish-*` jobs that verify a sha256 manifest, names and versions before
  uploading.
- PyPI uploads use `code/scripts/publish_pypi.py` (our OIDC exchange and upload
  API POST) instead of `pypa/gh-action-pypi-publish`. PyPI attestations are no
  longer produced.
- crates.io uses `code/scripts/publish_crates.py` instead of
  `rust-lang/crates-io-auth-action`.
- `dtolnay/rust-toolchain` is gone from `publish.yml` (the runner's rustup with
  the pinned toolchain); the npm job runs a checksum-pinned npm instead of
  `npm install -g`.
- `PyO3/maturin-action` and `ruby/setup-ruby` run only in read-only build jobs.
- `gem push` names `--host https://rubygems.org`; a gem whose metadata names
  another push host, or that carries extra tar members, is refused.
- The crates.io job accepts only the known `.cargo` configuration
  (`code/scripts/release_cargo_config.py`).
