# Fixed-width choice reference recipes

These standalone application-side recipes implement the model/input stage of
[SAFEX31](../../SAFEX31-fixed-width-choice-reference-evidence.md). They do not
change either frontend or the VM. No upstream observations have been produced
by this checkpoint.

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
independent reconstruction remain separate stages. These synthetic fixtures do
not establish full-language compatibility, practical usage coverage, resource
parity across engines, a performance result or release approval.
