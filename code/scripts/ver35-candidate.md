# Candidate byte identities

`ver35_candidate.py` is an internal host tool for
[VER35a](../specs/VER35a-candidate-identity-capture.md). It captures exact bytes
before the independent validation and hardware approval stages are connected.
Its current pilot is `rust/wasm-leb128` targeting `https://crates.io`.

Run `python3 code/scripts/ver35_candidate.py --help` for the command overview.
Both commands require package, version, registry, a full source revision,
artifact/declaration paths, and at least one named evidence and policy input.
For example, with finalized files in a private immutable `out/` snapshot:

```sh
python3 code/scripts/ver35_candidate.py capture \
  --package rust/wasm-leb128 --version 0.2.0 --registry https://crates.io \
  --source-revision "$(git rev-parse HEAD)" \
  --artifact out/wasm-leb128-0.2.0.crate \
  --declaration out/required_capabilities.json \
  --evidence runtime=out/runtime.json --evidence warrant=out/warrant.json \
  --policy capability=out/policy.json > out/candidate.json
```

Use the same input options with `check --record out/candidate.json` instead
of `capture` to recapture and compare. Supply the expected revision from the
trusted candidate checkout. The tool does not derive that identity from the
artifact or report. Keep behavior and capability evidence separately named.

The record contains canonical JSON with input lengths/SHA-256 identities and
no local paths. Capture streams bounded reads and refuses linked/special
files, linked ancestors, oversized inputs and observed changes. Current host
support requires POSIX descriptor-relative no-follow opens; Linux is the
initial validation platform. No file is extracted, executed or written by
the tool. stdout redirection is the caller's responsibility.

An identity match establishes equal bytes against the caller's expected
inputs. It does not authenticate reports, prove source/artifact correspondence,
qualify runtime/static/Warrant evidence or authorize release. The next trusted
validator must establish those relationships. No publishing workflow consumes
this record as approval. No signing key or registry credential is used.

Run checks from the repository root:

```sh
python3 -m unittest discover -s code/scripts/tests -p test_ver35_candidate.py
ruff check code/scripts/ver35_candidate.py code/scripts/tests/test_ver35_candidate.py
```

The portfolio-check shard also registers the regression suite for contracts
CI. Negative cases include each input class being changed, invented approval
fields, duplicate names/keys, noncanonical bytes, unsafe filesystem entries,
size limits and changing input metadata.
