# DW01: Dense-wire proof boundary

Dense wire is a small synthetic source language for exercising evidence
selection, original-byte provenance, and native ADJ composition. It has a target
identity, explicitly marked frames, and one fixed field-code and opcode table.
The content literal is opaque to the proof rules.

## Runtime contract

The dependency-free Python package takes a JSON-shaped request. The request
contains UTF-8 source text, target and frame geometry, and model proposals. Every
range is an absolute half-open UTF-8 byte interval. The caller supplies the
complete frame and cell inventory. The runtime verifies each interval and its
original delimiters, including that the inventory covers every source line and
every nonempty cell. Partial inventories fail before proof execution.

The package emits a self-contained ADJ program by combining byte-located facts
with its published rule text. The caller explicitly supplies the rule text, an
executable identifier, and a narrow executor accepting that identifier, the
program, and a maximum output byte count. The executor enforces that budget
during capture and returns UTF-8 native ADJ JSON bytes. Its consumer implementation
decides which executable and file or process capabilities are available.
Callers can construct a controlled bundle around a pinned executable and
packaged rule resource. The reusable runtime acquires no ambient host services
and returns the program and native proof for caller-managed persistence.

## Rule priorities

1. A report is in scope when its subject and encounter both match the original
   target literals byte for byte. Reference and question roles supply no report
   authority. Case and Unicode normalization remain significant.
2. Two distinct wire states for the same in-scope field make every site of that
   field ineligible. This check uses the full validated wire inventory, including
   sites the model omitted. Agreeing duplicate sites preserve their individual
   byte ranges and remain eligible.
3. An eligible site produces a model-backed assertion when the supplied site,
   owner, field, and state agree with the typed original wire evidence. Structural
   eligibility and model-backed assertions are reported separately.
4. Each assertion carries distinct field-code, state-opcode, and literal
   citations, as well as the original source and identity contexts. The runtime
   validates returned citations against its emitted source inventory. The
   original note bytes, canonical proposal set, and rule text determine an
   invocation digest used in source IDs. A native query returns the same
   invocation even when the request has no assertions.
5. The uncertain opcode supplies an explicit uncertainty finding when admitted.
   Conjunctions pair accepted sites from independent owners and express no
   clinical interpretation.

Canonical assertions use source-byte order. Duplicate model proposals collapse
at one site, while separate agreeing occurrences carry separate bindings.
The runtime independently checks complete native binding sets against the
original wire roles, target identities, field and state types, and proposals.
Missing or conflicting rows, invalid citations, and resource limit violations
fail the request. The runtime caps original input at 8,192 UTF-8 bytes, 24
frames, 32 cells, and 128 proposals. It enforces a 16 MiB output cap before
decoding the receipt. The resulting artifact is an educational controlled-language boundary.
Inference, learning, release data and biomedical evaluation live outside it.

## Verification

Use hand-built grammar fixtures for identity, authority, contradiction,
duplicate citations, uncertainty, and model agreement. Exercise the pure
runtime through ordinary Python test discovery. Run the integration scenarios
with an explicitly supplied offline native ADJ executable, recording the tested
executable identity locally.
