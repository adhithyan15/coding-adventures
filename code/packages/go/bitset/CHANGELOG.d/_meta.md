# Bitset change shards

Existing release notes remain in [CHANGELOG.md](../CHANGELOG.md).

The `kiln-*.json` files are the opt-in KILN07 declared-package pilot's immutable
build facts, with a human-readable `note`. Do not edit a published shard or
check in the generated Kiln BUILD. From the repository root, record changed
inputs and their hashes with:

```sh
python3 code/programs/go/kiln/ci/declared_package.py record \
  --repo . --note "Explain the source or build change"
```

The recorder derives predecessor links and content hashes. Disjoint source
changes combine without a shared sequence number. Same-key forks require an
explicit `record --resolve` after reconciling the source. See
[the pilot guide](../../../../programs/go/kiln/ci/DECLARED_PACKAGE.md).
