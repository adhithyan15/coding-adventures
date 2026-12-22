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
support requires Linux descriptor-relative no-follow/O_PATH opens and trusted
host-provided current-process procfs. Other platforms need separately qualified
operations and explicitly refuse here. No file is extracted, executed or written by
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

[VER35cu](../specs/VER35cu-pin-before-readable-open.md) strengthens the shared
reader: pin a leaf with O_PATH, require regular type and one link, then read-open
only that exact inode through the held `/proc/self/fd` directory. Follow only
the fixed trusted kernel `self` directory magic link, avoiding numeric PID
namespace assumptions; `fd` and every input ancestor/leaf remain no-follow.
Check the pin/read identity and descriptor stability and close every FD on
failure. A nonblocking readable open before fstat can already invoke a device;
it is not a safe type probe. Directory ancestors remain no-follow; leaf helper
names cannot contain traversal or separators. Existing bytes/caps/API/records
are unchanged. Host/procfs control, immutable staging and unseen ABA/multi-file
atomicity remain explicit trust limits. Also run `test_ver35_pinned_inputs.py`.

[VER35ey](../specs/VER35ey-pinned-input-owned-fault-seams.md) is a DESIGN-ONLY
follow-up for scoped owned fault interfaces in the pinned-input tests. Its
source inventory covers the shared opening helper and both native/archive test
suites (18detector findings at the stated baseline, not18independent operations).
Preserve every original flag, identity, no-readable-special-open, proc-self,
read bound, lifetime and cleanup assertion before removing any legacy patch.
The pin's normal-exit stamp check and the archive owner's exception-free exit
policy have different semantics and must stay explicit. Numeric FD invalidation
or a fake trace cannot establish kernel/race/host qualification.

No production/helper/API/policy/profile changes occur in that design; the exact
owned interface and error/lifecycle contract require separate review before
code. Generated Python host interfaces, real adapter trust and source/effects/
origin/consumer/F8/F13 qualification remain gaps. No device/native/SDK probe or
registry/signing action follows.
