# Fixed-width choice reference recipes

These standalone application-side recipes implement the model/input stage of
[SAFEX31](../../SAFEX31-fixed-width-choice-reference-evidence.md). They do not
change either frontend or the VM. The model/input stage was frozen before the
separately reviewed reference collector ran. Native observations and an
independent raw-frame/projection audit are now retained in [reference](reference).

`model.py` admits a closed bounded tree and interprets it twice: committed PEG
choice and regular-language endpoint retry. Positive fixtures require both to
agree at every UTF-8 starting boundary. The tests also retain the deliberately
unequal-width `a`/`ab` then `c` counterexample and show the two semantics differ.
Equal-width branch order is preserved structurally; a span-only match does not
prove which overlapping arm ran.

`cases.py` renders simple CR-free ASCII patterns and freezes 21 authored trees
for each frontend, with every ASCII input byte, Unicode/NUL text and bounded
composed witnesses. It uses no SafeX parser, compiler, VM or generated regex.
Rendering is an authored source candidate, not native acceptance evidence. No
Cartesian pattern-language enumeration or corpus sampling occurs.

Run the finite model checks from the repository root:

```sh
python3 -m unittest discover -s code/specs/evidence/safex-fixed-width-choice -v
```

Freeze inputs only into a fresh, caller-selected directory, before observing
either reference:

```sh
python3 code/specs/evidence/safex-fixed-width-choice/cases.py /path/to/fresh-run
```

The manifest binds recipe bytes and every expanded input. Existing destinations
are refused. Reference processes, protocol validation, retained raw outputs and
independent reconstruction are separate stages.

Both pinned upstream references accepted all 21 authored sources and matched
all 9,546 scope/text cells per frontend, with no refusals or discrepancies.
Rosie made 7,341 native prefix queries; WholeText/Search remain explicit
fixed-width adapters. The independent audit decoded all 189 raw request/response
files, checked every selected span, reconstructed both complete compact fixtures
and raw archives, and rejected five owned protocol corruptions without running
an engine. This is upstream/model agreement, not evidence that the new choice
profile has been implemented in SafeX.

`reference/manifest.json` binds 41 retained members. Historical executed
collector/projector/host and independent-auditor source bytes are inert gzip
members, alongside raw archives, original inputs/observations, compact fixtures,
recorded tool identities, pre/postflight records and source notes. No native
tool, executable, library or rlib is shipped. Reproducing native collection needs
the explicitly pinned external tools and the application paths declared by the
historical source; this is not a portable installer or clean-environment
reproduction claim. The recorded tool inventory is not a complete loader
attestation or filesystem/network sandbox. Historical handoff notes saying
"audit required" describe their production stage; the separate retained audit
records its later completion.

These synthetic fixtures do not establish full-language compatibility, practical
usage coverage, resource parity across engines, a performance result, a safety
proof or release approval. Source inputs were never repaired to fit upstream
outputs. Dataset mining and publication remain outside this experiment.
