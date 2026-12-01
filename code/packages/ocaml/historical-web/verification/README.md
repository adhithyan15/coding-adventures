# HWEB20 OCaml verification evidence

These opt-in checks are verification-only. They add no package dependency and
do not change `BUILD`. The runtime source audited here is
`79058c507e8afb3b860411ea717246d558718c75`.

Run from `code/packages/ocaml/historical-web` with the pinned toolchain:

```sh
export PYTHON=/workspace/.coding-adventures-tools/venv/bin/python
export HWEB_GO=/workspace/.coding-adventures-tools/go/bin/go
export OCAMLC=/workspace/.coding-adventures-tools/ocaml-toolchain/switch/_opam/bin/ocamlc
export OCAMLOPT=/workspace/.coding-adventures-tools/ocaml-toolchain/switch/_opam/bin/ocamlopt
"$PYTHON" verification/parity_audit.py
"$PYTHON" -O verification/parity_audit.py
OCAML_BACKEND=native "$PYTHON" verification/parity_audit.py
OCAML_BACKEND=native "$PYTHON" -O verification/parity_audit.py
"$PYTHON" verification/sat_octet_and_span.py
```

The parity audit copies both checked-in OCaml module files into a temporary
directory, compiles the public `.mli` before the implementation and adapter,
and links a streaming CLI without leaving compiler output in the source tree.
It supports bytecode (`OCAMLC`) and optimized native (`OCAMLOPT`) backends;
both use OCaml 5.2.1.
It compares the complete node and attribute arenas, plus root metadata, for the
14 shared HWEB00 documents and 5,000 deterministic generated inputs (seed
`0x48454218`) against the independent Python parser. Input is transmitted as
six hexadecimal digits per Unicode code point, so transport does not conflate
OCaml's byte strings with Unicode scalar sequences. Both ordinary Python and
`python -O` should report `matched=5014`.

The SAT checker authenticates the source `Char.code` address guard and extracts
the rejection bounds `0x21..0x7e`. The Go SAT solver must report SAT for a legal
octet, UNSAT for a disagreement with an independent exact-value set, and SAT
for both adjacent endpoint guard-removal controls. It also authenticates the
indexed scanner's negative-index and remaining-span checks. The span miter
compares subtraction-based admission with a widened mathematical sum over
nonnegative signed 16-bit offsets and lengths: legal span SAT, mismatch UNSAT,
and SAT when either the negative-index or pattern-length guard is removed.
These bounded results cover the two guards only. They do not prove HTML
parsing, HTTP framing, behavior outside the stated scanner bit width, or the
standard library UTF-8 decoder used by the package.
