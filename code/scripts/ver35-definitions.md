# Typed definition inventory data receiver

ver35_definitions.py is a host-free byte receiver for the closed VER35ag data
contract. It validates canonical structure only. A producer can fabricate a
structurally plausible inventory; every result still has source binding and
semantic completeness not-established and capability/eligibility not-evaluated.
No compiler producer, installed extraction or effect certificate is implemented
by this receiver slice.

    from ver35_definitions import decode_inventory
    captured = decode_inventory(inventory_bytes, profile="fixed-fixture")
    metadata = captured.describe()

The trusted caller chooses fixed-fixture or installed-codec externally. The
expected crate name, compiler commit, target and edition are fixed by that
profile, never inferred from untrusted record contents. Context strings are
still claims until the future assembler binds actual source/tool/runtime bytes.
The raw record's schema is ver35-local-definitions-v1; exact fields and the
supported28-kind/payload vocabulary are in VER35ag. Unsupported Static/Macro/
TestBinderConstraints and unknown fields/kinds/qualification values refuse.

Require1..4096 ordered contiguous local indices, one module root with no parent,
and earlier parent indices for every other node. Preserve non-callables and
implicit imports. This checks a rooted acyclic shape, not semantic parent-kind
relationships, full source coverage, callable instances or effects. Constructor
and impl payloads have only their explicit closed fields. Frozen tuples retain
definitions/payloads and exact canonical bytes without acquiring a host backend.

The pure shared ver35_json.py decoder refuses duplicate keys, floats/exponents/
nonfinite values, malformed UTF-8/JSON and resource overflow before schema
acceptance. Inventory limits are512KiB/depth8/65536structural separators. Exact
compact sorted ASCII JSON plus one LF is required; alternative spellings and
repair/re-encoding are not accepted as matching input. Core import and decode
perform no host path resolution, filesystem/process/network/environment access
or backend assembly.

Only the explicit application wrapper reads a host file through the existing
bounded no-follow descriptor reader:

    python3 -I /trusted/main/code/scripts/ver35_definitions_cli.py \
      --input /trusted/diagnostic/inventory.json --profile fixed-fixture
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_definitions.py
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_json.py

CLI output contains only unqualified identity/count/kind-count metadata, never
raw definitions or paths. A digest description is not a restorable cache.
Future producer and CAS02 static persistence require separate reviewed profiles.
The existing seven-role diagnostic store reuses the shared JSON decoder while
retaining its original schema,32depth/20000node limits and report-byte handling.

External/monomorphized definitions, call graphs, dispatch/callback/native/
intrinsic/assembly/drop/panic/allocation and dependency effects remain unresolved.
Generated narrow interfaces, independent declared/static/observed agreement,
Warrant/evidence/policy/source/artifact binding and hardware approval are still
required. F13 unavailable; no registry/account/key operation. #21236.
