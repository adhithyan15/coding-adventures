### Install Ruby in the publish path without a third-party action

`publish.yml` (`build-ruby`) and `deploy-ml-learning.yml` no longer run `ruby/setup-ruby`. `code/scripts/ci/install_ruby.py` downloads the prebuilt Ruby 3.4.12 from `ruby/ruby-builder`, refuses it unless its SHA-256 matches the committed pin (trust on first use: no signed digest is published), checks every archive entry, and unpacks it into the runner tool cache. Both jobs now run on `ubuntu-24.04`, and the action left the release allowlist. `ci.yml`, `kiln-census.yml` and `neural-framework.yml` still use it.
